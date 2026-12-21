use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(1);

pub fn repo_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("tests/e2e/rust must live 3 levels below repo root")
        .to_path_buf()
}

pub fn seed_corpus_dir() -> PathBuf {
    repo_root().join("seed-corpus")
}

pub fn fixtures_dir() -> PathBuf {
    repo_root().join("tests").join("e2e").join("fixtures")
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

pub struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    pub fn empty() -> Self {
        let idx = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "worldtree_e2e_{}_{}",
            std::process::id(),
            idx
        ));
        fs::create_dir_all(path.join("concepts")).expect("create concepts dir");
        fs::create_dir_all(path.join("logic")).expect("create logic dir");
        Self { path }
    }

    pub fn blank_root() -> Self {
        let idx = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "worldtree_e2e_blank_{}_{}",
            std::process::id(),
            idx
        ));
        fs::create_dir_all(&path).expect("create blank temp dir");
        Self { path }
    }

    pub fn from_seed() -> Self {
        let ws = Self::empty();
        copy_dir_recursive(&seed_corpus_dir(), ws.root()).expect("copy seed-corpus");
        ws
    }

    pub fn from_fixture(fixture_name: &str) -> Self {
        let ws = Self::empty();
        let src = fixtures_dir().join(fixture_name);
        copy_dir_recursive(&src, ws.root()).expect("copy fixture");
        ws
    }

    pub fn from_seed_with_fixture(fixture_name: &str) -> Self {
        let ws = Self::from_seed();
        let src = fixtures_dir().join(fixture_name);
        copy_dir_recursive(&src, ws.root()).expect("overlay fixture onto seed-corpus");
        ws
    }

    pub fn root(&self) -> &Path {
        &self.path
    }

    pub fn write_concept(&self, filename: &str, content: &str) -> PathBuf {
        let dir = self.path.join("concepts");
        fs::create_dir_all(&dir).expect("ensure concepts dir");
        let file = dir.join(filename);
        fs::write(&file, content).expect("write concept file");
        file
    }

    pub fn write_logic(&self, filename: &str, content: &str) -> PathBuf {
        let dir = self.path.join("logic");
        fs::create_dir_all(&dir).expect("ensure logic dir");
        let file = dir.join(filename);
        fs::write(&file, content).expect("write logic file");
        file
    }

    pub fn read_file(&self, rel: &str) -> String {
        fs::read_to_string(self.path.join(rel)).expect("read workspace file")
    }

    pub fn remove_file(&self, rel: &str) {
        let p = self.path.join(rel);
        if p.exists() {
            fs::remove_file(p).expect("remove workspace file");
        }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone)]
pub struct CliOutput {
    pub status_code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

pub fn resolve_worldtree_cli_bin() -> PathBuf {
    if let Ok(p) = std::env::var("WORLDTREE_CLI_BIN") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return pb;
        }
    }
    if let Some(p) = option_env!("CARGO_BIN_EXE_worldtree-cli") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return pb;
        }
    }
    let root = repo_root();
    for candidate in [
        root.join("target/debug/worldtree-cli"),
        root.join("target/release/worldtree-cli"),
    ] {
        if candidate.exists() {
            return candidate;
        }
    }
    panic!(
        "worldtree-cli binary not found; build it with `PATH=/usr/bin:$PATH cargo build -p worldtree-cli` or set WORLDTREE_CLI_BIN"
    );
}

pub fn run_worldtree_cli(args: &[&str]) -> CliOutput {
    let bin = resolve_worldtree_cli_bin();
    let out = Command::new(&bin)
        .args(args)
        .current_dir(repo_root())
        .output()
        .unwrap_or_else(|e| panic!("failed to execute {}: {e}", bin.display()));
    CliOutput {
        status_code: out.status.code(),
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl RecordedRequest {
    pub fn json_body(&self) -> Option<Value> {
        serde_json::from_str(&self.body).ok()
    }
}

#[derive(Debug, Clone)]
pub struct MockResponse {
    pub status: u16,
    pub reason: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl MockResponse {
    pub fn json(status: u16, payload: Value) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        Self {
            status,
            reason: status_reason(status).to_string(),
            headers,
            body: payload.to_string(),
        }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        let mut headers = BTreeMap::new();
        headers.insert("Content-Type".to_string(), "text/plain; charset=utf-8".to_string());
        Self {
            status,
            reason: status_reason(status).to_string(),
            headers,
            body: body.into(),
        }
    }
}

fn status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "OK",
    }
}

pub struct MockGitServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    handle: Option<JoinHandle<()>>,
}

impl MockGitServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest) -> MockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock HTTP port");
        listener
            .set_nonblocking(true)
            .expect("set mock listener nonblocking");
        let addr = listener.local_addr().expect("mock local_addr");
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let handler = Arc::new(handler);

        let stop_bg = Arc::clone(&stop);
        let reqs_bg = Arc::clone(&requests);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        if let Some(req) = read_http_request(&mut stream) {
                            reqs_bg.lock().expect("lock requests").push(req.clone());
                            let resp = handler(&req);
                            let _ = write_http_response(&mut stream, &resp);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            stop,
            requests,
            handle: Some(handle),
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("lock requests").clone()
    }

    pub fn clear_requests(&self) {
        self.requests.lock().expect("lock requests").clear();
    }
}

impl Drop for MockGitServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<RecordedRequest> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            if buf.is_empty() {
                return None;
            }
            header_end = buf.len();
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }

    let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head_str.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let raw_target = parts.next()?.to_string();

    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_target, String::new()),
    };

    let mut headers = BTreeMap::new();
    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_length = val.parse::<usize>().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }

    let mut body_bytes = buf[header_end..].to_vec();
    while body_bytes.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&chunk[..n]);
    }
    body_bytes.truncate(content_length);

    Some(RecordedRequest {
        method,
        path,
        query,
        headers,
        body: String::from_utf8_lossy(&body_bytes).to_string(),
    })
}

fn write_http_response(stream: &mut TcpStream, resp: &MockResponse) -> std::io::Result<()> {
    let mut raw = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        resp.body.len()
    );
    for (k, v) in &resp.headers {
        raw.push_str(&format!("{k}: {v}\r\n"));
    }
    raw.push_str("\r\n");
    stream.write_all(raw.as_bytes())?;
    stream.write_all(resp.body.as_bytes())?;
    stream.flush()
}

/// Configurable stateful mock supporting both GitHub REST v3 and Gitee REST v5 endpoints.
#[derive(Debug, Clone)]
pub struct MockGitScenario {
    pub user_login: String,
    pub upstream_owner: String,
    pub upstream_repo: String,
    pub base_branch: String,
    pub upstream_sha: String,
    pub auth_error_status: Option<u16>,
    pub device_token_sequence: Vec<Value>,
    pub fork_status: u16,
    pub fork_poll_404_count: usize,
    pub gitee_contents_conflict_status: Option<u16>,
    pub pr_number: u64,
    pub pr_state: String,
    pub pr_merged: bool,
    pub existing_files: BTreeMap<String, (String, String)>,
    pub upstream_files: BTreeMap<String, String>,
    pub created_branches: Vec<Value>,
    pub committed_files: Vec<(String, String, Value)>,
    pub created_prs: Vec<Value>,
    pub device_poll_calls: usize,
    pub fork_poll_calls: usize,
}

impl Default for MockGitScenario {
    fn default() -> Self {
        Self {
            user_login: "mock-contributor".to_string(),
            upstream_owner: "simple-calcate".to_string(),
            upstream_repo: "WorldTree".to_string(),
            base_branch: "main".to_string(),
            upstream_sha: "abc123upstreamsha456".to_string(),
            auth_error_status: None,
            device_token_sequence: vec![json!({
                "access_token": "gho_mock_token_123",
                "token_type": "bearer",
                "scope": "public_repo"
            })],
            fork_status: 202,
            fork_poll_404_count: 1,
            gitee_contents_conflict_status: None,
            pr_number: 42,
            pr_state: "open".to_string(),
            pr_merged: false,
            existing_files: BTreeMap::new(),
            upstream_files: BTreeMap::new(),
            created_branches: Vec::new(),
            committed_files: Vec::new(),
            created_prs: Vec::new(),
            device_poll_calls: 0,
            fork_poll_calls: 0,
        }
    }
}

pub fn start_stateful_mock_server(
    scenario: MockGitScenario,
) -> (MockGitServer, Arc<Mutex<MockGitScenario>>) {
    let state = Arc::new(Mutex::new(scenario));
    let state_ref = Arc::clone(&state);

    let server = MockGitServer::start(move |req| {
        let mut st = state_ref.lock().expect("lock scenario");
        let norm_path = req.path.strip_prefix("/api/v5").map(|s| format!("/v5{s}")).unwrap_or_else(|| req.path.clone());
        let is_gitee = norm_path.starts_with("/v5/");
        let api_path = norm_path.strip_prefix("/v5").unwrap_or(&norm_path).to_string();

        // GitHub Device Flow endpoints
        if req.method == "POST" && api_path == "/login/device/code" {
            return MockResponse::json(
                200,
                json!({
                    "device_code": "dev_code_999",
                    "user_code": "WT88-2026",
                    "verification_uri": "https://github.com/login/device",
                    "expires_in": 900,
                    "interval": 0
                }),
            );
        }

        if req.method == "POST" && api_path == "/login/oauth/access_token" {
            let idx = st.device_poll_calls.min(st.device_token_sequence.len().saturating_sub(1));
            st.device_poll_calls += 1;
            let payload = st
                .device_token_sequence
                .get(idx)
                .cloned()
                .unwrap_or_else(|| json!({"error": "expired_token"}));
            return MockResponse::json(200, payload);
        }

        if req.method == "POST" && api_path == "/oauth/token" {
            return MockResponse::json(
                200,
                json!({
                    "access_token": "gitee_oauth_token_789",
                    "token_type": "bearer"
                }),
            );
        }

        if let Some(err_code) = st.auth_error_status {
            return MockResponse::json(
                err_code,
                json!({ "message": "Bad credentials" }),
            );
        }

        // User verification
        if req.method == "GET" && api_path == "/user" {
            return MockResponse::json(
                200,
                json!({
                    "login": st.user_login,
                    "name": "Mock Contributor"
                }),
            );
        }

        // Fork creation
        if req.method == "POST" && api_path.ends_with("/forks") {
            return MockResponse::json(
                st.fork_status,
                json!({
                    "full_name": format!("{}/{}", st.user_login, st.upstream_repo),
                    "default_branch": st.base_branch
                }),
            );
        }

        // Async fork poll: GET /repos/{user}/{repo}
        if req.method == "GET"
            && api_path == format!("/repos/{}/{}", st.user_login, st.upstream_repo)
        {
            st.fork_poll_calls += 1;
            if st.fork_poll_calls <= st.fork_poll_404_count {
                return MockResponse::json(404, json!({"message": "Not Found"}));
            }
            return MockResponse::json(
                200,
                json!({
                    "full_name": format!("{}/{}", st.user_login, st.upstream_repo),
                    "default_branch": st.base_branch
                }),
            );
        }

        // Upstream repo metadata / branch ref
        if req.method == "GET"
            && (api_path.contains("/git/ref/heads/") || api_path.contains("/git/refs/heads/"))
        {
            return MockResponse::json(
                200,
                json!({
                    "ref": format!("refs/heads/{}", st.base_branch),
                    "object": { "sha": st.upstream_sha }
                }),
            );
        }

        if req.method == "GET" && api_path.contains("/branches/") {
            return MockResponse::json(
                200,
                json!({
                    "name": st.base_branch,
                    "commit": { "sha": st.upstream_sha }
                }),
            );
        }

        // Branch creation (GitHub git/refs vs Gitee POST /branches)
        if req.method == "POST" && (api_path.ends_with("/git/refs") || api_path.ends_with("/branches")) {
            if let Some(val) = req.json_body() {
                st.created_branches.push(val);
            }
            return MockResponse::json(201, json!({ "ref": "refs/heads/contrib/mock" }));
        }

        // Git tree listing for upstream sync
        if req.method == "GET" && api_path.contains("/git/trees/") {
            let tree: Vec<Value> = st
                .upstream_files
                .keys()
                .map(|p| {
                    json!({
                        "path": p,
                        "type": "blob",
                        "sha": format!("sha_{p}")
                    })
                })
                .collect();
            return MockResponse::json(
                200,
                json!({
                    "sha": st.upstream_sha,
                    "tree": tree,
                    "truncated": false
                }),
            );
        }

        // Directory / file contents (GET)
        if req.method == "GET" && api_path.contains("/contents/") {
            let rel_path = api_path
                .split_once("/contents/")
                .map(|(_, p)| p.to_string())
                .unwrap_or_default();

            if let Some(content) = st.upstream_files.get(&rel_path) {
                let encoded = base64::engine::general_purpose::STANDARD.encode(content.as_bytes());
                return MockResponse::json(
                    200,
                    json!({
                        "type": "file",
                        "path": rel_path,
                        "sha": format!("sha_{rel_path}"),
                        "encoding": "base64",
                        "content": encoded
                    }),
                );
            }

            // Directory listing if rel_path matches prefix (e.g. "concepts" or "logic")
            let dir_prefix = format!("{}/", rel_path.trim_end_matches('/'));
            let contents_prefix = req
                .path
                .split_once("/contents/")
                .map(|(pre, _)| pre)
                .unwrap_or("");
            let host_opt = req.headers.get("host").cloned();
            let entries: Vec<Value> = st
                .upstream_files
                .iter()
                .filter(|(k, _)| k.starts_with(&dir_prefix))
                .map(|(k, content)| {
                    let mut item = json!({
                        "type": "file",
                        "name": k.rsplit('/').next().unwrap_or(k),
                        "path": k,
                        "sha": format!("sha_{k}")
                    });
                    if let Some(ref host) = host_opt {
                        item["url"] = Value::String(format!(
                            "http://{host}{contents_prefix}/contents/{k}"
                        ));
                    } else {
                        item["content"] = Value::String(
                            base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
                        );
                    }
                    item
                })
                .collect();
            if !entries.is_empty() {
                return MockResponse::json(200, Value::Array(entries));
            }

            if let Some((sha, content)) = st.existing_files.get(&rel_path) {
                let encoded = base64::engine::general_purpose::STANDARD.encode(content.as_bytes());
                return MockResponse::json(
                    200,
                    json!({
                        "type": "file",
                        "path": rel_path,
                        "sha": sha,
                        "encoding": "base64",
                        "content": encoded
                    }),
                );
            }

            return MockResponse::json(404, json!({"message": "Not Found"}));
        }

        // File creation / update (PUT or Gitee POST /contents/{path})
        if (req.method == "PUT" || (is_gitee && req.method == "POST")) && api_path.contains("/contents/") {
            if let Some(err_status) = st.gitee_contents_conflict_status {
                if is_gitee {
                    return MockResponse::json(
                        err_status,
                        json!({"message": "Branch or file sha conflict"}),
                    );
                }
            }
            let rel_path = api_path
                .split_once("/contents/")
                .map(|(_, p)| p.to_string())
                .unwrap_or_default();
            let body_json = req.json_body().unwrap_or_else(|| json!({}));
            st.committed_files
                .push((req.method.clone(), rel_path.clone(), body_json.clone()));
            return MockResponse::json(
                if req.method == "POST" { 201 } else { 200 },
                json!({
                    "content": { "path": rel_path, "sha": "new_sha_999" },
                    "commit": { "sha": "commit_sha_999" }
                }),
            );
        }

        // PR creation
        if req.method == "POST" && api_path.ends_with("/pulls") {
            let body_json = req.json_body().unwrap_or_else(|| json!({}));
            st.created_prs.push(body_json);
            let num = st.pr_number;
            return MockResponse::json(
                201,
                json!({
                    "number": num,
                    "html_url": format!("https://mock.git/{}/{}/pull/{}", st.upstream_owner, st.upstream_repo, num),
                    "state": "open"
                }),
            );
        }

        // PR status poll
        if req.method == "GET" && api_path.contains("/pulls/") {
            let num = st.pr_number;
            return MockResponse::json(
                200,
                json!({
                    "number": num,
                    "html_url": format!("https://mock.git/{}/{}/pull/{}", st.upstream_owner, st.upstream_repo, num),
                    "state": st.pr_state,
                    "merged": st.pr_merged
                }),
            );
        }

        MockResponse::json(404, json!({"message": format!("Unhandled mock route: {} {}", req.method, req.path)}))
    });

    (server, state)
}
