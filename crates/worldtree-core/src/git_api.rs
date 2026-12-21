use crate::error::{Result, WorldTreeError};
use crate::models::{
    CardType, ContributionRecord, ContributionStatus, DagReport, DraftAction, DraftChange,
    GitPlatform, RepoConfig, StepStatus, SubmitProgressStep, SyncedCardFile, SyncedCorpusSnapshot,
    ValidationReport,
};
use crate::parser::extract_bracket_links;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use chrono::Utc;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

const URI_COMPONENT_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const GITEE_NO_DEVICE_FLOW_NOTICE: &str = "Gitee OpenAPI v5 暂不支持 RFC 8628 设备配对码（Device Flow）登录协议。请使用浏览器 OAuth 授权码回环登录，或在下方直接粘贴 Gitee 私人令牌（Private Token）。";

#[derive(Debug, Clone)]
pub struct GitClientOptions {
    pub fork_poll_attempts: usize,
    pub fork_poll_interval: Duration,
    pub request_timeout: Duration,
}

impl Default for GitClientOptions {
    fn default() -> Self {
        Self {
            fork_poll_attempts: 12,
            fork_poll_interval: Duration::from_millis(1500),
            request_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodeInfo {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeviceTokenPoll {
    Pending {
        slow_down: bool,
        suggested_interval_secs: u64,
    },
    Authorized {
        access_token: String,
        username: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthIdentity {
    pub access_token: String,
    pub username: String,
}

pub struct GitHostClient {
    http: Client,
    options: GitClientOptions,
}

impl GitHostClient {
    pub fn new() -> Result<Self> {
        Self::with_options(GitClientOptions::default())
    }

    pub fn with_options(options: GitClientOptions) -> Result<Self> {
        let http = Client::builder()
            .user_agent("WorldTree-KnowledgeMap/0.1")
            .timeout(options.request_timeout)
            .build()
            .map_err(|e| WorldTreeError::GitHost(format!("初始化 HTTP 客户端失败：{e}")))?;
        Ok(Self { http, options })
    }

    fn effective_api_base(config: &RepoConfig) -> String {
        if let Some(custom) = &config.api_base_url {
            let trimmed = custom.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        match config.platform {
            GitPlatform::GitHub => "https://api.github.com".to_string(),
            GitPlatform::Gitee => "https://gitee.com/api/v5".to_string(),
        }
    }

    fn effective_oauth_base(config: &RepoConfig) -> String {
        if let Some(custom) = &config.oauth_base_url {
            let trimmed = custom.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        match config.platform {
            GitPlatform::GitHub => "https://github.com".to_string(),
            GitPlatform::Gitee => "https://gitee.com".to_string(),
        }
    }

    fn translate_http_error(platform: GitPlatform, status: u16, detail: &str) -> WorldTreeError {
        let pname = platform.display_name();
        let trimmed = detail.trim();
        let suffix = if trimmed.is_empty() {
            String::new()
        } else {
            format!("（{trimmed}）")
        };
        let msg = match status {
            401 => format!("{pname} 授权已失效或令牌无效，请重新登录或检查 Access Token。"),
            403 => format!(
                "{pname} 拒绝了该操作，可能是权限不足（需要 repo / public_repo 权限）或触发速率限制。{suffix}"
            ),
            404 => format!(
                "在 {pname} 上未找到目标仓库、分支或目录，请核对仓库拥有者与名称是否正确。{suffix}"
            ),
            409 | 422 => format!(
                "{pname} 校验未通过（可能存在同名分支、文件冲突或重复 Pull Request）：{trimmed}"
            ),
            _ => format!("{pname} 接口返回异常（HTTP {status}）：{trimmed}"),
        };
        WorldTreeError::GitHost(msg)
    }

    fn redact_sensitive_tokens(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(idx) = rest.find("access_token=") {
            let (before, after_key) = rest.split_at(idx + "access_token=".len());
            out.push_str(before);
            out.push_str("***");
            let end = after_key
                .find(|c: char| matches!(c, '&' | ' ' | '\t' | '\r' | '\n' | '"' | '\'' | ')' | ']'))
                .unwrap_or(after_key.len());
            rest = &after_key[end..];
        }
        out.push_str(rest);
        out
    }

    fn map_reqwest_error(err: reqwest::Error) -> WorldTreeError {
        let clean = Self::redact_sensitive_tokens(&err.without_url().to_string());
        WorldTreeError::GitHost(format!(
            "网络请求异常，你的本地草稿已安全保存在本机，恢复网络后可随时重试。（{clean}）"
        ))
    }

    fn encode_segment(s: &str) -> String {
        utf8_percent_encode(s, URI_COMPONENT_SET).to_string()
    }

    fn encode_repo_path(path: &str) -> String {
        path.trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .map(Self::encode_segment)
            .collect::<Vec<_>>()
            .join("/")
    }

    fn apply_github_headers(&self, req: reqwest::RequestBuilder, token: &str) -> reqwest::RequestBuilder {
        let req = req.header("Accept", "application/vnd.github+json");
        if token.trim().is_empty() {
            req
        } else {
            req.bearer_auth(token.trim())
        }
    }

    fn apply_gitee_auth(
        &self,
        req: reqwest::RequestBuilder,
        token: &str,
    ) -> reqwest::RequestBuilder {
        let req = req.header("Accept", "application/json");
        if token.trim().is_empty() {
            req
        } else {
            req.bearer_auth(token.trim())
        }
    }

    async fn read_error_detail(resp: reqwest::Response) -> (u16, String) {
        let status = resp.status().as_u16();
        let text = Self::redact_sensitive_tokens(&resp.text().await.unwrap_or_default());
        if let Ok(val) = serde_json::from_str::<Value>(&text)
            && let Some(msg) = val.get("message").and_then(|v| v.as_str())
        {
            return (status, Self::redact_sensitive_tokens(msg));
        }
        (status, text)
    }

    pub async fn request_github_device_code(&self, config: &RepoConfig) -> Result<DeviceCodeInfo> {
        let client_id = config.oauth_client_id.trim();
        if client_id.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先配置 GitHub OAuth Client ID。".to_string(),
            ));
        }
        let oauth_base = Self::effective_oauth_base(config);
        let url = format!("{oauth_base}/login/device/code");
        let resp = self
            .http
            .post(&url)
            .header("Accept", "application/json")
            .json(&json!({
                "client_id": client_id,
                "scope": "public_repo read:user"
            }))
            .send()
            .await
            .map_err(Self::map_reqwest_error)?;

        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(
                GitPlatform::GitHub,
                status,
                &detail,
            ));
        }

        let body: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        if let Some(err) = body.get("error").and_then(|v| v.as_str()) {
            let desc = body
                .get("error_description")
                .and_then(|v| v.as_str())
                .unwrap_or(err);
            return Err(WorldTreeError::GitHost(format!(
                "获取 GitHub 设备配对码失败：{desc}"
            )));
        }

        Ok(DeviceCodeInfo {
            device_code: body["device_code"]
                .as_str()
                .ok_or_else(|| WorldTreeError::GitHost("GitHub 未返回 device_code。".into()))?
                .to_string(),
            user_code: body["user_code"]
                .as_str()
                .ok_or_else(|| WorldTreeError::GitHost("GitHub 未返回 user_code。".into()))?
                .to_string(),
            verification_uri: body["verification_uri"]
                .as_str()
                .unwrap_or("https://github.com/login/device")
                .to_string(),
            expires_in: body["expires_in"].as_u64().unwrap_or(900),
            interval: body["interval"].as_u64().unwrap_or(5),
        })
    }

    pub async fn poll_github_device_token(
        &self,
        config: &RepoConfig,
        device_code: &str,
    ) -> Result<DeviceTokenPoll> {
        let client_id = config.oauth_client_id.trim();
        if client_id.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先配置 GitHub OAuth Client ID。".to_string(),
            ));
        }
        let oauth_base = Self::effective_oauth_base(config);
        let url = format!("{oauth_base}/login/oauth/access_token");
        let resp = self
            .http
            .post(&url)
            .header("Accept", "application/json")
            .json(&json!({
                "client_id": client_id,
                "device_code": device_code,
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code"
            }))
            .send()
            .await
            .map_err(Self::map_reqwest_error)?;

        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(
                GitPlatform::GitHub,
                status,
                &detail,
            ));
        }

        let body: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        if let Some(err) = body.get("error").and_then(|v| v.as_str()) {
            return match err {
                "authorization_pending" => Ok(DeviceTokenPoll::Pending {
                    slow_down: false,
                    suggested_interval_secs: body["interval"].as_u64().unwrap_or(5),
                }),
                "slow_down" => Ok(DeviceTokenPoll::Pending {
                    slow_down: true,
                    suggested_interval_secs: body["interval"].as_u64().unwrap_or(10),
                }),
                "expired_token" => Err(WorldTreeError::GitHost(
                    "GitHub 设备配对码已过期，请重新生成配对码并完成确认。".to_string(),
                )),
                "access_denied" => Err(WorldTreeError::GitHost(
                    "你已取消或拒绝了 GitHub 授权请求。".to_string(),
                )),
                other => {
                    let desc = body
                        .get("error_description")
                        .and_then(|v| v.as_str())
                        .unwrap_or(other);
                    Err(WorldTreeError::GitHost(format!("GitHub 授权失败：{desc}")))
                }
            };
        }

        let access_token = body["access_token"]
            .as_str()
            .ok_or_else(|| WorldTreeError::GitHost("GitHub 授权响应中缺少 access_token。".into()))?
            .to_string();

        let username = self
            .fetch_authenticated_username(config, GitPlatform::GitHub, &access_token)
            .await?;

        Ok(DeviceTokenPoll::Authorized {
            access_token,
            username,
        })
    }

    pub fn gitee_oauth_authorize_url(
        config: &RepoConfig,
        redirect_uri: &str,
        state: &str,
    ) -> Result<String> {
        let client_id = config.oauth_client_id.trim();
        if client_id.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先配置 Gitee OAuth Client ID，或直接使用私人令牌（Private Token）。"
                    .to_string(),
            ));
        }
        let oauth_base = Self::effective_oauth_base(config);
        Ok(format!(
            "{oauth_base}/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&scope=user_info%20projects%20pull_requests&state={}",
            Self::encode_segment(client_id),
            Self::encode_segment(redirect_uri),
            Self::encode_segment(state),
        ))
    }

    pub async fn exchange_gitee_oauth_code(
        &self,
        config: &RepoConfig,
        code: &str,
        redirect_uri: &str,
    ) -> Result<AuthIdentity> {
        let client_id = config.oauth_client_id.trim();
        if client_id.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先配置 Gitee OAuth Client ID。".to_string(),
            ));
        }
        let oauth_base = Self::effective_oauth_base(config);
        let url = format!("{oauth_base}/oauth/token");
        let resp = self
            .http
            .post(&url)
            .header("Accept", "application/json")
            .json(&json!({
                "grant_type": "authorization_code",
                "code": code,
                "client_id": client_id,
                "client_secret": config.oauth_client_secret.trim(),
                "redirect_uri": redirect_uri,
            }))
            .send()
            .await
            .map_err(Self::map_reqwest_error)?;

        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(
                GitPlatform::Gitee,
                status,
                &detail,
            ));
        }

        let body: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        let access_token = body["access_token"]
            .as_str()
            .ok_or_else(|| WorldTreeError::GitHost("Gitee 未返回 access_token，请检查应用密钥与回调地址。".into()))?
            .to_string();

        let username = self
            .fetch_authenticated_username(config, GitPlatform::Gitee, &access_token)
            .await?;

        Ok(AuthIdentity {
            access_token,
            username,
        })
    }

    pub async fn bind_oauth_loopback_listener() -> Result<(TcpListener, String)> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let redirect_uri = format!("http://127.0.0.1:{}/callback", addr.port());
        Ok((listener, redirect_uri))
    }

    pub async fn await_oauth_loopback_code(
        listener: TcpListener,
        expected_state: &str,
        timeout: Duration,
    ) -> Result<String> {
        let accept_res = tokio::time::timeout(timeout, listener.accept())
            .await
            .map_err(|_| {
                WorldTreeError::GitHost("等待浏览器 OAuth 回调超时，请重新发起授权。".to_string())
            })?;
        let (mut socket, _) = accept_res?;
        let mut buf = vec![0u8; 4096];
        let n = socket.read(&mut buf).await?;
        let req_str = String::from_utf8_lossy(&buf[..n]);
        let first_line = req_str.lines().next().unwrap_or("");
        let target = first_line.split_whitespace().nth(1).unwrap_or("");
        let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");

        let mut code: Option<String> = None;
        let mut state: Option<String> = None;
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let decoded = percent_encoding::percent_decode_str(v)
                    .decode_utf8_lossy()
                    .to_string();
                match k {
                    "code" => code = Some(decoded),
                    "state" => state = Some(decoded),
                    _ => {}
                }
            }
        }

        let html_body = "<!doctype html><html><meta charset='utf-8'><body><h2>授权成功，可返回 WorldTree 继续操作。</h2></body></html>";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html_body.len(),
            html_body
        );
        let _ = socket.write_all(response.as_bytes()).await;
        let _ = socket.shutdown().await;

        if state.as_deref() != Some(expected_state) {
            return Err(WorldTreeError::GitHost(
                "OAuth 回调 state 校验失败，已拦截本次授权。".to_string(),
            ));
        }

        code.filter(|c| !c.trim().is_empty()).ok_or_else(|| {
            WorldTreeError::GitHost("OAuth 回调未包含授权码 code，请重新登录。".to_string())
        })
    }

    async fn fetch_authenticated_username(
        &self,
        config: &RepoConfig,
        platform: GitPlatform,
        token: &str,
    ) -> Result<String> {
        let api_base = Self::effective_api_base(config);
        let url = match platform {
            GitPlatform::GitHub => format!("{api_base}/user"),
            GitPlatform::Gitee => {
                format!("{api_base}/user?access_token={}", Self::encode_segment(token))
            }
        };
        let req = match platform {
            GitPlatform::GitHub => self.apply_github_headers(self.http.get(&url), token),
            GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&url), token),
        };
        let resp = req.send().await.map_err(Self::map_reqwest_error)?;
        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(platform, status, &detail));
        }
        let body: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        let login = body["login"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                WorldTreeError::GitHost(format!(
                    "{} 未返回账号用户名（login）。",
                    platform.display_name()
                ))
            })?;
        Ok(login.to_string())
    }

    async fn fetch_dir_markdown_files(
        &self,
        config: &RepoConfig,
        dir_rel: &str,
    ) -> Result<Vec<SyncedCardFile>> {
        let clean_dir = dir_rel.trim().trim_matches('/');
        if clean_dir.is_empty() {
            return Ok(Vec::new());
        }
        let api_base = Self::effective_api_base(config);
        let owner = Self::encode_segment(config.owner.trim());
        let repo = Self::encode_segment(config.repo.trim());
        let enc_dir = Self::encode_repo_path(clean_dir);
        let enc_branch = Self::encode_segment(config.base_branch.trim());
        let token = config.token.trim();

        let mut url = format!("{api_base}/repos/{owner}/{repo}/contents/{enc_dir}?ref={enc_branch}");
        if config.platform == GitPlatform::Gitee && !token.is_empty() {
            url.push_str(&format!("&access_token={}", Self::encode_segment(token)));
        }

        let req = match config.platform {
            GitPlatform::GitHub => self.apply_github_headers(self.http.get(&url), token),
            GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&url), token),
        };
        let resp = req.send().await.map_err(Self::map_reqwest_error)?;
        if resp.status().as_u16() == 404 {
            return Ok(Vec::new());
        }
        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(config.platform, status, &detail));
        }

        let items: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        let Some(arr) = items.as_array() else {
            return Ok(Vec::new());
        };

        let mut files = Vec::new();
        for item in arr {
            let is_file = item["type"].as_str() == Some("file");
            let name = item["name"].as_str().unwrap_or("");
            if !is_file || !name.ends_with(".md") {
                continue;
            }
            let stem = name.strip_suffix(".md").unwrap_or(name).to_string();
            let path = item["path"]
                .as_str()
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("{clean_dir}/{name}"));

            let content = self.download_content_item(config, item).await?;
            files.push(SyncedCardFile {
                id: stem,
                path,
                content,
            });
        }
        files.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(files)
    }

    async fn download_content_item(&self, config: &RepoConfig, item: &Value) -> Result<String> {
        let token = config.token.trim();
        if let Some(dl_url) = item["download_url"].as_str().filter(|s| !s.is_empty()) {
            let mut req = self.http.get(dl_url);
            if !token.is_empty() {
                req = req.bearer_auth(token);
            }
            if let Ok(resp) = req.send().await
                && resp.status().is_success()
            {
                return resp.text().await.map_err(Self::map_reqwest_error);
            }
        }

        if let Some(b64) = item["content"].as_str().filter(|s| !s.is_empty()) {
            return Self::decode_base64_content(b64);
        }

        if let Some(api_url) = item["url"].as_str().filter(|s| !s.is_empty()) {
            let req = match config.platform {
                GitPlatform::GitHub => self.apply_github_headers(self.http.get(api_url), token),
                GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(api_url), token),
            };
            let resp = req.send().await.map_err(Self::map_reqwest_error)?;
            if !resp.status().is_success() {
                let (status, detail) = Self::read_error_detail(resp).await;
                return Err(Self::translate_http_error(config.platform, status, &detail));
            }
            let blob: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
            if let Some(b64) = blob["content"].as_str() {
                return Self::decode_base64_content(b64);
            }
        }

        Err(WorldTreeError::GitHost(format!(
            "无法读取远程文件 {} 的内容。",
            item["path"].as_str().unwrap_or("")
        )))
    }

    fn decode_base64_content(b64: &str) -> Result<String> {
        let compact: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = BASE64_STANDARD
            .decode(compact.as_bytes())
            .map_err(|e| WorldTreeError::Parse(format!("Base64 内容解码失败：{e}")))?;
        String::from_utf8(bytes)
            .map_err(|e| WorldTreeError::Parse(format!("文件内容不是有效 UTF-8：{e}")))
    }

    pub async fn sync_upstream_corpus(&self, config: &RepoConfig) -> Result<SyncedCorpusSnapshot> {
        if config.owner.trim().is_empty() || config.repo.trim().is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先填写目标仓库的拥有者（Owner）与仓库名（Repo）。".to_string(),
            ));
        }

        let concepts = self
            .fetch_dir_markdown_files(config, &config.concepts_dir)
            .await?;
        let logic = self
            .fetch_dir_markdown_files(config, &config.logic_dir)
            .await?;
        let head_sha = self.try_fetch_branch_sha(config, config.owner.trim()).await;

        Ok(SyncedCorpusSnapshot {
            platform: config.platform,
            repo_full_name: format!("{}/{}", config.owner.trim(), config.repo.trim()),
            base_branch: config.base_branch.trim().to_string(),
            head_sha,
            synced_at: Utc::now().to_rfc3339(),
            concepts,
            logic,
        })
    }

    async fn try_fetch_branch_sha(&self, config: &RepoConfig, owner: &str) -> Option<String> {
        let api_base = Self::effective_api_base(config);
        let enc_owner = Self::encode_segment(owner);
        let enc_repo = Self::encode_segment(config.repo.trim());
        let enc_branch_path = Self::encode_repo_path(config.base_branch.trim());
        let enc_branch = Self::encode_segment(config.base_branch.trim());
        let token = config.token.trim();

        match config.platform {
            GitPlatform::GitHub => {
                let url = format!(
                    "{api_base}/repos/{enc_owner}/{enc_repo}/git/ref/heads/{enc_branch_path}"
                );
                let resp = self
                    .apply_github_headers(self.http.get(&url), token)
                    .send()
                    .await
                    .ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let val: Value = resp.json().await.ok()?;
                val["object"]["sha"].as_str().map(ToString::to_string)
            }
            GitPlatform::Gitee => {
                let mut url =
                    format!("{api_base}/repos/{enc_owner}/{enc_repo}/branches/{enc_branch}");
                if !token.is_empty() {
                    url.push_str(&format!("?access_token={}", Self::encode_segment(token)));
                }
                let resp = self
                    .apply_gitee_auth(self.http.get(&url), token)
                    .send()
                    .await
                    .ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let val: Value = resp.json().await.ok()?;
                val["commit"]["sha"].as_str().map(ToString::to_string)
            }
        }
    }

    pub fn build_pr_body(
        changes: &[DraftChange],
        dag: &DagReport,
        validation: &ValidationReport,
    ) -> String {
        let mut lines: Vec<String> = Vec::new();
        lines.push("## 语料变更摘要".to_string());
        for c in changes {
            let kind_label = match c.card_type {
                CardType::Concept => "概念",
                CardType::Logic => "逻辑",
            };
            let action_label = match c.action {
                DraftAction::Added => "新增",
                DraftAction::Modified => "修改",
                DraftAction::Deleted => "删除",
            };
            lines.push(format!(
                "- [{action_label}][{kind_label}] **{}** (`{}`)",
                c.title, c.path
            ));
        }

        let red_link_terms: HashSet<&str> =
            dag.red_links.iter().map(|r| r.term.as_str()).collect();
        let mut introduced_redlinks = BTreeSet::new();
        for c in changes {
            if c.action != DraftAction::Deleted {
                for term in extract_bracket_links(&c.after_content) {
                    if red_link_terms.contains(term.as_str()) {
                        introduced_redlinks.insert(term);
                    }
                }
            }
        }

        lines.push(String::new());
        lines.push("## 新增与待认领红链词条".to_string());
        if introduced_redlinks.is_empty() {
            lines.push("- 本次变更未引入新的待定义红链词条。".to_string());
        } else {
            let list = introduced_redlinks
                .iter()
                .map(|t| format!("`[[{t}]]`"))
                .collect::<Vec<_>>()
                .join("、");
            lines.push(format!(
                "- 本次变更涉及待认领红链词条（{} 个）：{list}",
                introduced_redlinks.len()
            ));
        }
        if !dag.red_links.is_empty() {
            let pool_preview = dag
                .red_links
                .iter()
                .take(8)
                .map(|r| format!("`[[{}]]`({}次)", r.term, r.citation_count))
                .collect::<Vec<_>>()
                .join("、");
            lines.push(format!(
                "- 当前全库红链任务池（共 {} 个）：{pool_preview}",
                dag.red_links.len()
            ));
        }

        lines.push(String::new());
        lines.push("## 本地 DAG 无环与格式校验报告".to_string());
        lines.push("- **DAG 环检测**：通过（0 条闭环）".to_string());
        lines.push(format!(
            "- **格式与边界校验**：通过（{} 项阻断错误，{} 条风格建议）",
            validation.error_count, validation.warning_count
        ));
        lines.push(format!(
            "- **动态拓扑深度**：最大深度 `L{}`（节点总数 {}）",
            dag.max_depth,
            dag.nodes.len()
        ));

        lines.join("\n")
    }

    async fn ensure_fork(
        &self,
        config: &RepoConfig,
        token: &str,
        username: &str,
    ) -> Result<String> {
        let upstream_owner = config.owner.trim();
        if username.eq_ignore_ascii_case(upstream_owner) {
            return Ok(upstream_owner.to_string());
        }

        let api_base = Self::effective_api_base(config);
        let enc_user = Self::encode_segment(username);
        let enc_owner = Self::encode_segment(upstream_owner);
        let enc_repo = Self::encode_segment(config.repo.trim());

        let check_fork_url = match config.platform {
            GitPlatform::GitHub => format!("{api_base}/repos/{enc_user}/{enc_repo}"),
            GitPlatform::Gitee => format!(
                "{api_base}/repos/{enc_user}/{enc_repo}?access_token={}",
                Self::encode_segment(token)
            ),
        };
        let check_req = match config.platform {
            GitPlatform::GitHub => self.apply_github_headers(self.http.get(&check_fork_url), token),
            GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&check_fork_url), token),
        };
        let check_resp = check_req.send().await.map_err(Self::map_reqwest_error)?;
        if check_resp.status().is_success() {
            return Ok(username.to_string());
        }
        if check_resp.status().as_u16() != 404 {
            let (status, detail) = Self::read_error_detail(check_resp).await;
            return Err(Self::translate_http_error(config.platform, status, &detail));
        }

        // Trigger Fork
        let fork_url = format!("{api_base}/repos/{enc_owner}/{enc_repo}/forks");
        let fork_resp = match config.platform {
            GitPlatform::GitHub => {
                self.apply_github_headers(self.http.post(&fork_url), token)
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?
            }
            GitPlatform::Gitee => {
                self.apply_gitee_auth(self.http.post(&fork_url), token)
                    .json(&json!({ "access_token": token }))
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?
            }
        };
        if !fork_resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(fork_resp).await;
            return Err(Self::translate_http_error(config.platform, status, &detail));
        }

        // Poll fork readiness instead of fixed sleep
        let attempts = self.options.fork_poll_attempts.max(1);
        for attempt in 0..attempts {
            let poll_req = match config.platform {
                GitPlatform::GitHub => {
                    self.apply_github_headers(self.http.get(&check_fork_url), token)
                }
                GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&check_fork_url), token),
            };
            if let Ok(resp) = poll_req.send().await
                && resp.status().is_success()
            {
                if config.platform == GitPlatform::GitHub {
                    let ref_url = format!(
                        "{api_base}/repos/{enc_user}/{enc_repo}/git/ref/heads/{}",
                        Self::encode_repo_path(config.base_branch.trim())
                    );
                    if let Ok(r_resp) = self
                        .apply_github_headers(self.http.get(&ref_url), token)
                        .send()
                        .await
                        && r_resp.status().is_success()
                    {
                        return Ok(username.to_string());
                    }
                } else {
                    return Ok(username.to_string());
                }
            }
            if attempt + 1 < attempts {
                tokio::time::sleep(self.options.fork_poll_interval).await;
            }
        }

        Err(WorldTreeError::GitHost(format!(
            "{} Fork 仍在异步初始化中，请稍候几秒后重试提交。",
            config.platform.display_name()
        )))
    }

    async fn create_branch_from_upstream(
        &self,
        config: &RepoConfig,
        token: &str,
        fork_owner: &str,
        branch_name: &str,
    ) -> Result<()> {
        let api_base = Self::effective_api_base(config);
        let enc_owner = Self::encode_segment(config.owner.trim());
        let enc_fork = Self::encode_segment(fork_owner);
        let enc_repo = Self::encode_segment(config.repo.trim());
        let enc_base_path = Self::encode_repo_path(config.base_branch.trim());
        let enc_base = Self::encode_segment(config.base_branch.trim());

        match config.platform {
            GitPlatform::GitHub => {
                let ref_url =
                    format!("{api_base}/repos/{enc_owner}/{enc_repo}/git/ref/heads/{enc_base_path}");
                let ref_resp = self
                    .apply_github_headers(self.http.get(&ref_url), token)
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?;
                if !ref_resp.status().is_success() {
                    let (status, detail) = Self::read_error_detail(ref_resp).await;
                    return Err(Self::translate_http_error(
                        GitPlatform::GitHub,
                        status,
                        &detail,
                    ));
                }
                let ref_json: Value = ref_resp.json().await.map_err(Self::map_reqwest_error)?;
                let base_sha = ref_json["object"]["sha"]
                    .as_str()
                    .ok_or_else(|| {
                        WorldTreeError::GitHost("无法获取上游主干最新 commit SHA。".to_string())
                    })?;

                let create_url = format!("{api_base}/repos/{enc_fork}/{enc_repo}/git/refs");
                let create_resp = self
                    .apply_github_headers(self.http.post(&create_url), token)
                    .json(&json!({
                        "ref": format!("refs/heads/{branch_name}"),
                        "sha": base_sha,
                    }))
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?;
                if !create_resp.status().is_success() {
                    let (status, detail) = Self::read_error_detail(create_resp).await;
                    return Err(Self::translate_http_error(
                        GitPlatform::GitHub,
                        status,
                        &detail,
                    ));
                }
                Ok(())
            }
            GitPlatform::Gitee => {
                let upstream_branch_url = format!(
                    "{api_base}/repos/{enc_owner}/{enc_repo}/branches/{enc_base}?access_token={}",
                    Self::encode_segment(token)
                );
                let up_resp = self
                    .apply_gitee_auth(self.http.get(&upstream_branch_url), token)
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?;
                let upstream_sha = if up_resp.status().is_success() {
                    let val: Value = up_resp.json().await.map_err(Self::map_reqwest_error)?;
                    val["commit"]["sha"].as_str().map(ToString::to_string)
                } else {
                    None
                };

                let refs_candidate = upstream_sha
                    .clone()
                    .unwrap_or_else(|| config.base_branch.trim().to_string());
                let create_url = format!("{api_base}/repos/{enc_fork}/{enc_repo}/branches");
                let create_resp = self
                    .apply_gitee_auth(self.http.post(&create_url), token)
                    .json(&json!({
                        "access_token": token,
                        "refs": refs_candidate,
                        "branch_name": branch_name,
                    }))
                    .send()
                    .await
                    .map_err(Self::map_reqwest_error)?;

                if create_resp.status().is_success() {
                    return Ok(());
                }

                let (status, detail) = Self::read_error_detail(create_resp).await;
                if upstream_sha.is_some() && (status == 404 || status == 422) {
                    let fallback_resp = self
                        .apply_gitee_auth(self.http.post(&create_url), token)
                        .json(&json!({
                            "access_token": token,
                            "refs": config.base_branch.trim(),
                            "branch_name": branch_name,
                        }))
                        .send()
                        .await
                        .map_err(Self::map_reqwest_error)?;
                    if fallback_resp.status().is_success() {
                        return Ok(());
                    }
                    let (fb_status, fb_detail) = Self::read_error_detail(fallback_resp).await;
                    return Err(WorldTreeError::GitHost(format!(
                        "在 Gitee Fork 仓库创建分支失败（若你的 Fork 长期未同步上游，请先在 Gitee 仓库页点击「强制同步」后重试）：{}",
                        Self::translate_http_error(GitPlatform::Gitee, fb_status, &fb_detail)
                    )));
                }

                Err(Self::translate_http_error(
                    GitPlatform::Gitee,
                    status,
                    &detail,
                ))
            }
        }
    }

    async fn get_existing_file_sha(
        &self,
        config: &RepoConfig,
        token: &str,
        fork_owner: &str,
        clean_path: &str,
        branch_name: &str,
    ) -> Result<Option<String>> {
        let api_base = Self::effective_api_base(config);
        let enc_fork = Self::encode_segment(fork_owner);
        let enc_repo = Self::encode_segment(config.repo.trim());
        let enc_path = Self::encode_repo_path(clean_path);
        let enc_branch = Self::encode_segment(branch_name);

        let url = match config.platform {
            GitPlatform::GitHub => format!(
                "{api_base}/repos/{enc_fork}/{enc_repo}/contents/{enc_path}?ref={enc_branch}"
            ),
            GitPlatform::Gitee => format!(
                "{api_base}/repos/{enc_fork}/{enc_repo}/contents/{enc_path}?ref={enc_branch}&access_token={}",
                Self::encode_segment(token)
            ),
        };
        let req = match config.platform {
            GitPlatform::GitHub => self.apply_github_headers(self.http.get(&url), token),
            GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&url), token),
        };
        let resp = req.send().await.map_err(Self::map_reqwest_error)?;
        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(config.platform, status, &detail));
        }
        let val: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        Ok(val["sha"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(ToString::to_string))
    }

    async fn commit_single_change(
        &self,
        config: &RepoConfig,
        token: &str,
        fork_owner: &str,
        branch_name: &str,
        change: &DraftChange,
    ) -> Result<()> {
        let clean_path = change.path.trim_matches('/');
        let existing_sha = self
            .get_existing_file_sha(config, token, fork_owner, clean_path, branch_name)
            .await?;

        let api_base = Self::effective_api_base(config);
        let enc_fork = Self::encode_segment(fork_owner);
        let enc_repo = Self::encode_segment(config.repo.trim());
        let enc_path = Self::encode_repo_path(clean_path);
        let base_url = format!("{api_base}/repos/{enc_fork}/{enc_repo}/contents/{enc_path}");

        let action_word = match change.action {
            DraftAction::Added => "add",
            DraftAction::Modified => "update",
            DraftAction::Deleted => "delete",
        };
        let commit_message = format!("corpus({action_word}): {} ({clean_path})", change.title);

        match config.platform {
            GitPlatform::GitHub => {
                if change.action == DraftAction::Deleted {
                    let Some(sha) = existing_sha else {
                        return Ok(());
                    };
                    let resp = self
                        .apply_github_headers(self.http.delete(&base_url), token)
                        .json(&json!({
                            "message": commit_message,
                            "sha": sha,
                            "branch": branch_name,
                        }))
                        .send()
                        .await
                        .map_err(Self::map_reqwest_error)?;
                    if !resp.status().is_success() {
                        let (status, detail) = Self::read_error_detail(resp).await;
                        return Err(Self::translate_http_error(
                            GitPlatform::GitHub,
                            status,
                            &detail,
                        ));
                    }
                    Ok(())
                } else {
                    let encoded = BASE64_STANDARD.encode(change.after_content.as_bytes());
                    let mut payload = json!({
                        "message": commit_message,
                        "content": encoded,
                        "branch": branch_name,
                    });
                    if let Some(sha) = existing_sha {
                        payload["sha"] = Value::String(sha);
                    }
                    let resp = self
                        .apply_github_headers(self.http.put(&base_url), token)
                        .json(&payload)
                        .send()
                        .await
                        .map_err(Self::map_reqwest_error)?;
                    if !resp.status().is_success() {
                        let (status, detail) = Self::read_error_detail(resp).await;
                        return Err(Self::translate_http_error(
                            GitPlatform::GitHub,
                            status,
                            &detail,
                        ));
                    }
                    Ok(())
                }
            }
            GitPlatform::Gitee => {
                if change.action == DraftAction::Deleted {
                    let Some(sha) = existing_sha else {
                        return Ok(());
                    };
                    let del_url = format!(
                        "{base_url}?access_token={}&sha={}&message={}&branch={}",
                        Self::encode_segment(token),
                        Self::encode_segment(&sha),
                        Self::encode_segment(&commit_message),
                        Self::encode_segment(branch_name),
                    );
                    let resp = self
                        .apply_gitee_auth(self.http.delete(&del_url), token)
                        .send()
                        .await
                        .map_err(Self::map_reqwest_error)?;
                    if !resp.status().is_success() {
                        let (status, detail) = Self::read_error_detail(resp).await;
                        return Err(Self::translate_http_error(
                            GitPlatform::Gitee,
                            status,
                            &detail,
                        ));
                    }
                    Ok(())
                } else {
                    let encoded = BASE64_STANDARD.encode(change.after_content.as_bytes());
                    if let Some(sha) = existing_sha {
                        let resp = self
                            .apply_gitee_auth(self.http.put(&base_url), token)
                            .json(&json!({
                                "access_token": token,
                                "content": encoded,
                                "sha": sha,
                                "message": commit_message,
                                "branch": branch_name,
                            }))
                            .send()
                            .await
                            .map_err(Self::map_reqwest_error)?;
                        if !resp.status().is_success() {
                            let (status, detail) = Self::read_error_detail(resp).await;
                            return Err(Self::translate_http_error(
                                GitPlatform::Gitee,
                                status,
                                &detail,
                            ));
                        }
                    } else {
                        // Gitee POST new file MUST include `"branch": branch_name`
                        let resp = self
                            .apply_gitee_auth(self.http.post(&base_url), token)
                            .json(&json!({
                                "access_token": token,
                                "content": encoded,
                                "message": commit_message,
                                "branch": branch_name,
                            }))
                            .send()
                            .await
                            .map_err(Self::map_reqwest_error)?;
                        if !resp.status().is_success() {
                            let (status, detail) = Self::read_error_detail(resp).await;
                            return Err(Self::translate_http_error(
                                GitPlatform::Gitee,
                                status,
                                &detail,
                            ));
                        }
                    }
                    Ok(())
                }
            }
        }
    }

    pub async fn submit_contribution_pr<F>(
        &self,
        config: &RepoConfig,
        token: &str,
        changes: &[DraftChange],
        dag: &DagReport,
        validation: &ValidationReport,
        mut on_progress: F,
    ) -> Result<ContributionRecord>
    where
        F: FnMut(&[SubmitProgressStep]),
    {
        if !validation.can_submit || !dag.cycles.is_empty() || validation.error_count > 0 {
            return Err(WorldTreeError::ValidationBlocked(format!(
                "当前存在 {} 条闭环和 {} 项阻断错误，请先修复后再提交 PR。",
                dag.cycles.len(),
                validation.error_count
            )));
        }
        if changes.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "当前没有任何本地变更可提交。".to_string(),
            ));
        }
        if config.owner.trim().is_empty() || config.repo.trim().is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先配置目标仓库的拥有者（Owner）与仓库名（Repo）。".to_string(),
            ));
        }
        let clean_token = if token.trim().is_empty() {
            config.token.trim()
        } else {
            token.trim()
        };
        if clean_token.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先完成登录授权或填写 Access Token。".to_string(),
            ));
        }

        let mut steps = vec![
            SubmitProgressStep {
                key: "auth".into(),
                label: "核验账号授权状态".into(),
                status: StepStatus::Pending,
                detail: None,
            },
            SubmitProgressStep {
                key: "fork".into(),
                label: "检查或自动 Fork 上游仓库".into(),
                status: StepStatus::Pending,
                detail: None,
            },
            SubmitProgressStep {
                key: "branch".into(),
                label: "同步主干最新 SHA 并新建分支".into(),
                status: StepStatus::Pending,
                detail: None,
            },
            SubmitProgressStep {
                key: "commit".into(),
                label: "通过 REST API 写入变更 Markdown".into(),
                status: StepStatus::Pending,
                detail: None,
            },
            SubmitProgressStep {
                key: "pr".into(),
                label: "自动发起附带校验报告的 Pull Request".into(),
                status: StepStatus::Pending,
                detail: None,
            },
        ];
        on_progress(&steps);

        // Step 1: auth
        steps[0].status = StepStatus::Running;
        on_progress(&steps);
        let username = match self
            .fetch_authenticated_username(config, config.platform, clean_token)
            .await
        {
            Ok(u) => {
                steps[0].status = StepStatus::Done;
                steps[0].detail = Some(format!("已认证：{u}"));
                on_progress(&steps);
                u
            }
            Err(e) => {
                steps[0].status = StepStatus::Error;
                steps[0].detail = Some(e.to_string());
                on_progress(&steps);
                return Err(e);
            }
        };

        // Step 2: fork
        steps[1].status = StepStatus::Running;
        on_progress(&steps);
        let fork_owner = match self.ensure_fork(config, clean_token, &username).await {
            Ok(fo) => {
                steps[1].status = StepStatus::Done;
                steps[1].detail = Some(format!("目标分支仓库：{fo}/{}", config.repo.trim()));
                on_progress(&steps);
                fo
            }
            Err(e) => {
                steps[1].status = StepStatus::Error;
                steps[1].detail = Some(e.to_string());
                on_progress(&steps);
                return Err(e);
            }
        };

        // Step 3: branch
        steps[2].status = StepStatus::Running;
        on_progress(&steps);
        let first_id = changes
            .first()
            .map(|c| c.card_id.as_str())
            .unwrap_or("corpus");
        let safe_slug: String = first_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(24)
            .collect();
        let safe_slug = if safe_slug.is_empty() {
            "corpus".to_string()
        } else {
            safe_slug
        };
        let ts = Utc::now().format("%Y%m%d%H%M%S").to_string();
        let branch_name = format!("contrib/{safe_slug}-{ts}");

        if let Err(e) = self
            .create_branch_from_upstream(config, clean_token, &fork_owner, &branch_name)
            .await
        {
            steps[2].status = StepStatus::Error;
            steps[2].detail = Some(e.to_string());
            on_progress(&steps);
            return Err(e);
        }
        steps[2].status = StepStatus::Done;
        steps[2].detail = Some(format!("分支：{branch_name}"));
        on_progress(&steps);

        // Step 4: commit changes
        steps[3].status = StepStatus::Running;
        on_progress(&steps);
        for (idx, change) in changes.iter().enumerate() {
            if let Err(e) = self
                .commit_single_change(config, clean_token, &fork_owner, &branch_name, change)
                .await
            {
                steps[3].status = StepStatus::Error;
                steps[3].detail = Some(e.to_string());
                on_progress(&steps);
                return Err(e);
            }
            steps[3].detail = Some(format!("已写入 {}/{} 个文件", idx + 1, changes.len()));
            on_progress(&steps);
        }
        steps[3].status = StepStatus::Done;
        on_progress(&steps);

        // Step 5: open PR
        steps[4].status = StepStatus::Running;
        on_progress(&steps);

        let pr_title = if changes.len() == 1 {
            format!("corpus: 更新「{}」", changes[0].title)
        } else {
            format!(
                "corpus: 提交 {} 项概念与逻辑语料变更（{} 等）",
                changes.len(),
                changes[0].title
            )
        };
        let pr_body = Self::build_pr_body(changes, dag, validation);
        let head_ref = if fork_owner.eq_ignore_ascii_case(config.owner.trim()) {
            branch_name.clone()
        } else {
            format!("{fork_owner}:{branch_name}")
        };

        let api_base = Self::effective_api_base(config);
        let enc_owner = Self::encode_segment(config.owner.trim());
        let enc_repo = Self::encode_segment(config.repo.trim());
        let pr_url_endpoint = format!("{api_base}/repos/{enc_owner}/{enc_repo}/pulls");

        let pr_resp = match config.platform {
            GitPlatform::GitHub => self
                .apply_github_headers(self.http.post(&pr_url_endpoint), clean_token)
                .json(&json!({
                    "title": pr_title,
                    "head": head_ref,
                    "base": config.base_branch.trim(),
                    "body": pr_body,
                }))
                .send()
                .await
                .map_err(Self::map_reqwest_error)?,
            GitPlatform::Gitee => self
                .apply_gitee_auth(self.http.post(&pr_url_endpoint), clean_token)
                .json(&json!({
                    "access_token": clean_token,
                    "title": pr_title,
                    "head": head_ref,
                    "base": config.base_branch.trim(),
                    "body": pr_body,
                }))
                .send()
                .await
                .map_err(Self::map_reqwest_error)?,
        };

        if !pr_resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(pr_resp).await;
            let err = Self::translate_http_error(config.platform, status, &detail);
            steps[4].status = StepStatus::Error;
            steps[4].detail = Some(err.to_string());
            on_progress(&steps);
            return Err(err);
        }

        let pr_json: Value = pr_resp.json().await.map_err(Self::map_reqwest_error)?;
        let pr_number = pr_json["number"].as_u64();
        let html_url = pr_json["html_url"].as_str().unwrap_or("").to_string();

        steps[4].status = StepStatus::Done;
        steps[4].detail = Some(html_url.clone());
        on_progress(&steps);

        Ok(ContributionRecord {
            id: format!("contrib_{ts}_{}", pr_number.unwrap_or(0)),
            timestamp: Utc::now().to_rfc3339(),
            platform: config.platform,
            repo_full_name: format!("{}/{}", config.owner.trim(), config.repo.trim()),
            branch_name,
            pr_url: html_url,
            pr_number,
            title: pr_title,
            changed_count: changes.len(),
            status: ContributionStatus::Submitted,
        })
    }

    pub async fn fetch_pr_status(
        &self,
        config: &RepoConfig,
        token: &str,
        pr_number: u64,
    ) -> Result<ContributionRecord> {
        let clean_token = if token.trim().is_empty() {
            config.token.trim()
        } else {
            token.trim()
        };
        let api_base = Self::effective_api_base(config);
        let enc_owner = Self::encode_segment(config.owner.trim());
        let enc_repo = Self::encode_segment(config.repo.trim());

        let url = match config.platform {
            GitPlatform::GitHub => {
                format!("{api_base}/repos/{enc_owner}/{enc_repo}/pulls/{pr_number}")
            }
            GitPlatform::Gitee => {
                let mut u =
                    format!("{api_base}/repos/{enc_owner}/{enc_repo}/pulls/{pr_number}");
                if !clean_token.is_empty() {
                    u.push_str(&format!(
                        "?access_token={}",
                        Self::encode_segment(clean_token)
                    ));
                }
                u
            }
        };

        let req = match config.platform {
            GitPlatform::GitHub => self.apply_github_headers(self.http.get(&url), clean_token),
            GitPlatform::Gitee => self.apply_gitee_auth(self.http.get(&url), clean_token),
        };
        let resp = req.send().await.map_err(Self::map_reqwest_error)?;
        if !resp.status().is_success() {
            let (status, detail) = Self::read_error_detail(resp).await;
            return Err(Self::translate_http_error(config.platform, status, &detail));
        }

        let body: Value = resp.json().await.map_err(Self::map_reqwest_error)?;
        let state_str = body["state"].as_str().unwrap_or("");
        let merged_at = body["merged_at"].as_str().filter(|s| !s.is_empty());
        let merged_flag = body["merged"].as_bool() == Some(true);

        let status = match config.platform {
            GitPlatform::GitHub => {
                if merged_at.is_some() || merged_flag {
                    ContributionStatus::Merged
                } else if state_str == "open" {
                    ContributionStatus::Open
                } else {
                    ContributionStatus::Closed
                }
            }
            GitPlatform::Gitee => {
                if state_str == "merged" || merged_at.is_some() {
                    ContributionStatus::Merged
                } else if state_str == "open" {
                    ContributionStatus::Open
                } else {
                    ContributionStatus::Closed
                }
            }
        };

        Ok(ContributionRecord {
            id: format!("pr_{pr_number}"),
            timestamp: body["updated_at"]
                .as_str()
                .or_else(|| body["created_at"].as_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            platform: config.platform,
            repo_full_name: format!("{}/{}", config.owner.trim(), config.repo.trim()),
            branch_name: body["head"]["ref"]
                .as_str()
                .or_else(|| body["head"]["label"].as_str())
                .unwrap_or("")
                .to_string(),
            pr_url: body["html_url"].as_str().unwrap_or("").to_string(),
            pr_number: Some(pr_number),
            title: body["title"].as_str().unwrap_or("").to_string(),
            changed_count: 0,
            status,
        })
    }
}
