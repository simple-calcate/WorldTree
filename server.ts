import 'dotenv/config';
import { GoogleGenAI, Type, type Content } from '@google/genai';
import express from 'express';
import fs from 'fs';
import http from 'http';
import path from 'path';
import { pathToFileURL } from 'url';
import { createServer as createViteServer } from 'vite';

const PORT = Number(process.env.PORT || 3000);
const UPSTREAM_FETCH_TIMEOUT_MS = Number(process.env.WORLDTREE_UPSTREAM_TIMEOUT_MS || 20_000);
export const app = express();
app.use(express.json({ limit: '10mb' }));

class UpstreamResponseError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = 'UpstreamResponseError';
    this.status = status;
  }
}

function upstreamSignal(timeoutMs = UPSTREAM_FETCH_TIMEOUT_MS): AbortSignal {
  return AbortSignal.timeout(timeoutMs);
}

function redactSensitive(text: string): string {
  return text.replace(/([?&]access_token=)[^&\s"']+/gi, '$1***');
}

function formatCatchError(err: unknown, networkFallback: string): { status: number; message: string } {
  if (err instanceof UpstreamResponseError) {
    return { status: err.status, message: err.message };
  }
  if (err instanceof Error && (err.name === 'TimeoutError' || err.name === 'AbortError')) {
    return { status: 504, message: '请求上游服务超时，请检查网络连接后重试。' };
  }
  return { status: 502, message: networkFallback };
}

async function parseUpstreamJson<T>(
  response: globalThis.Response,
  platform: string,
  contextLabel: string
): Promise<T> {
  const rawText = await response.text();
  if (!rawText.trim()) {
    if (!response.ok) {
      throw new UpstreamResponseError(
        response.status || 502,
        translateHttpError(response.status || 502, platform, contextLabel)
      );
    }
    return {} as T;
  }
  try {
    return JSON.parse(rawText) as T;
  } catch {
    const preview = redactSensitive(rawText.replace(/\s+/g, ' ').trim().slice(0, 140));
    if (!response.ok) {
      throw new UpstreamResponseError(
        response.status || 502,
        translateHttpError(response.status || 502, platform, preview || '上游返回非 JSON 响应')
      );
    }
    throw new UpstreamResponseError(
      502,
      `${contextLabel}：上游服务返回了无法解析的非 JSON 响应。`
    );
  }
}

function readMarkdownDir(dirPath: string): Array<{ id: string; filename: string; content: string }> {
  if (!fs.existsSync(dirPath)) return [];
  return fs
    .readdirSync(dirPath)
    .filter((f) => f.endsWith('.md'))
    .sort()
    .map((filename) => ({
      id: filename.replace(/\.md$/, ''),
      filename,
      content: fs.readFileSync(path.join(dirPath, filename), 'utf8'),
    }));
}

function getApiBase(platform: string, apiBaseUrl?: string): string {
  if (apiBaseUrl && apiBaseUrl.trim()) {
    return apiBaseUrl.trim().replace(/\/+$/, '');
  }
  return platform === 'gitee' ? 'https://gitee.com/api/v5' : 'https://api.github.com';
}

function getOAuthBase(platform: string, oauthBaseUrl?: string): string {
  if (oauthBaseUrl && oauthBaseUrl.trim()) {
    return oauthBaseUrl.trim().replace(/\/+$/, '');
  }
  return platform === 'gitee' ? 'https://gitee.com' : 'https://github.com';
}

function encodeSegment(seg: string): string {
  return encodeURIComponent(seg);
}

function encodeRepoPath(repoPath: string): string {
  return repoPath
    .replace(/^\/+|\/+$/g, '')
    .split('/')
    .filter(Boolean)
    .map((s) => encodeURIComponent(s))
    .join('/');
}

async function waitForForkReady(
  apiBase: string,
  forkOwner: string,
  repo: string,
  headers: Record<string, string>,
  maxAttempts = 8,
  intervalMs = 600
): Promise<boolean> {
  const checkUrl = `${apiBase}/repos/${encodeSegment(forkOwner)}/${encodeSegment(repo)}`;
  for (let i = 0; i < maxAttempts; i++) {
    try {
      const checkRes = await fetch(checkUrl, { headers, signal: upstreamSignal() });
      if (checkRes.ok) return true;
    } catch {
      // Retry until ready
    }
    if (i < maxAttempts - 1) {
      await new Promise((r) => setTimeout(r, intervalMs));
    }
  }
  return false;
}

function buildAuthHeaders(platform: string, token?: string): Record<string, string> {
  const headers: Record<string, string> = {
    Accept: 'application/vnd.github+json',
    'User-Agent': 'Concept-DAG-Corpus-Studio/1.0',
  };
  if (token && token.trim()) {
    headers.Authorization =
      platform === 'gitee' ? `Bearer ${token.trim()}` : `Bearer ${token.trim()}`;
  }
  return headers;
}

function translateHttpError(status: number, platform: string, fallback: string): string {
  const name = platform === 'gitee' ? 'Gitee' : 'GitHub';
  if (status === 401) return `${name} 授权已失效或令牌无效，请重新登录或检查 Access Token。`;
  if (status === 403) return `${name} 拒绝了该操作，可能是权限不足（需要 repo / public_repo 权限）或触发速率限制。`;
  if (status === 404) return `在 ${name} 上未找到目标仓库、分支或目录，请核对仓库拥有者与名称是否正确。`;
  if (status === 422) return `${name} 校验未通过（可能存在同名分支或重复 Pull Request）：${fallback}`;
  return `${name} 接口返回异常 (${status})：${fallback}`;
}

// 1. Load seed corpus from local filesystem (seed-corpus/concepts & seed-corpus/logic)
app.get('/api/corpus/seed', (_req, res) => {
  try {
    const root = process.cwd();
    const concepts = readMarkdownDir(path.join(root, 'seed-corpus', 'concepts'));
    const logic = readMarkdownDir(path.join(root, 'seed-corpus', 'logic'));
    res.json({ concepts, logic });
  } catch (err) {
    res.status(500).json({
      error: '读取本地示范语料失败，请检查 seed-corpus 目录权限。',
      detail: err instanceof Error ? err.message : String(err),
    });
  }
});

// 2. GitHub OAuth Device Flow: Request 8-character pairing code (CORS-free proxy)
app.post('/api/github/device-code', async (req, res) => {
  const { clientId, oauthBaseUrl } = req.body as { clientId?: string; oauthBaseUrl?: string };
  if (!clientId || !clientId.trim()) {
    return res.status(400).json({
      error: '请先填写 GitHub OAuth App 的 Client ID，或直接使用下方 Personal Access Token 授权。',
    });
  }

  try {
    const oauthBase = getOAuthBase('github', oauthBaseUrl);
    const response = await fetch(`${oauthBase}/login/device/code`, {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        client_id: clientId.trim(),
        scope: 'public_repo read:user',
      }),
      signal: upstreamSignal(),
    });

    const data = await parseUpstreamJson<Record<string, unknown>>(
      response,
      'github',
      '获取 GitHub 设备配对码失败'
    );
    if (!response.ok || data.error) {
      return res.status(400).json({
        error: `获取 GitHub 设备配对码失败：${String(data.error_description || data.error || '请检查 Client ID 是否已开启 Device Flow')}`,
      });
    }

    res.json(data);
  } catch (err) {
    const mapped = formatCatchError(err, '无法连接 GitHub 授权服务器，请检查网络连接。');
    res.status(mapped.status).json({
      error: mapped.message,
      detail: err instanceof Error ? redactSensitive(err.message) : redactSensitive(String(err)),
    });
  }
});

// 3. GitHub OAuth Device Flow: Poll for Access Token
app.post('/api/github/device-token', async (req, res) => {
  const { clientId, deviceCode, apiBaseUrl, oauthBaseUrl } = req.body as {
    clientId?: string;
    deviceCode?: string;
    apiBaseUrl?: string;
    oauthBaseUrl?: string;
  };
  if (!clientId || !deviceCode) {
    return res.status(400).json({ error: '缺少 Client ID 或设备配对凭证。' });
  }

  try {
    const oauthBase = getOAuthBase('github', oauthBaseUrl);
    const apiBase = getApiBase('github', apiBaseUrl);
    const response = await fetch(`${oauthBase}/login/oauth/access_token`, {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        client_id: clientId.trim(),
        device_code: deviceCode,
        grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
      }),
      signal: upstreamSignal(),
    });

    const data = await parseUpstreamJson<Record<string, unknown>>(
      response,
      'github',
      '轮询 GitHub 授权状态失败'
    );
    if (data.access_token) {
      // Fetch username so UI displays friendly login identity
      const userRes = await fetch(`${apiBase}/user`, {
        headers: buildAuthHeaders('github', String(data.access_token)),
        signal: upstreamSignal(),
      });
      const user = userRes.ok
        ? await parseUpstreamJson<{ login?: string }>(userRes, 'github', '获取 GitHub 用户信息失败')
        : {};
      return res.json({
        status: 'authorized',
        accessToken: data.access_token,
        username: user.login || '',
      });
    }

    if (data.error === 'authorization_pending' || data.error === 'slow_down') {
      return res.json({ status: 'pending', error: data.error });
    }

    return res.status(400).json({
      status: 'failed',
      error: `授权未完成：${String(data.error_description || data.error || '配对码已过期，请重新获取')}`,
    });
  } catch (err) {
    const mapped = formatCatchError(err, '轮询 GitHub 授权状态时网络异常，请稍后重试。');
    res.status(mapped.status).json({
      error: mapped.message,
      detail: err instanceof Error ? redactSensitive(err.message) : redactSensitive(String(err)),
    });
  }
});

// 3b. Gitee OAuth2 Authorization Code Flow (Gitee v5 does not support Device Flow)
app.post('/api/gitee/oauth-url', (req, res) => {
  const { clientId, redirectUri, state = 'worldtree', oauthBaseUrl } = req.body as {
    clientId?: string;
    redirectUri?: string;
    state?: string;
    oauthBaseUrl?: string;
  };
  if (!clientId || !clientId.trim()) {
    return res.status(400).json({
      error: '请先填写 Gitee OAuth 应用的 Client ID，或直接使用私人令牌（Private Token）。',
    });
  }
  if (!redirectUri || !redirectUri.trim()) {
    return res.status(400).json({ error: '缺少 OAuth 回调地址 (redirectUri)。' });
  }
  const oauthBase = getOAuthBase('gitee', oauthBaseUrl);
  const url = `${oauthBase}/oauth/authorize?client_id=${encodeSegment(clientId.trim())}&redirect_uri=${encodeSegment(redirectUri.trim())}&response_type=code&scope=user_info%20projects%20pull_requests&state=${encodeSegment(state)}`;
  return res.json({ url });
});

app.post('/api/gitee/oauth-exchange', async (req, res) => {
  const { clientId, clientSecret = '', code, redirectUri, apiBaseUrl, oauthBaseUrl } = req.body as {
    clientId?: string;
    clientSecret?: string;
    code?: string;
    redirectUri?: string;
    apiBaseUrl?: string;
    oauthBaseUrl?: string;
  };
  if (!clientId?.trim() || !code?.trim() || !redirectUri?.trim()) {
    return res.status(400).json({ error: '缺少 Gitee Client ID、授权码或回调地址。' });
  }

  try {
    const oauthBase = getOAuthBase('gitee', oauthBaseUrl);
    const apiBase = getApiBase('gitee', apiBaseUrl);
    const tokenRes = await fetch(`${oauthBase}/oauth/token`, {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        grant_type: 'authorization_code',
        code: code.trim(),
        client_id: clientId.trim(),
        client_secret: clientSecret.trim(),
        redirect_uri: redirectUri.trim(),
      }),
      signal: upstreamSignal(),
    });

    const tokenData = await parseUpstreamJson<Record<string, unknown>>(
      tokenRes,
      'gitee',
      'Gitee 授权码换取令牌失败'
    );
    if (!tokenRes.ok || !tokenData.access_token) {
      return res.status(400).json({
        error: `Gitee 授权码换取令牌失败：${String(tokenData.error_description || tokenData.message || tokenData.error || '请检查应用密钥与回调地址')}`,
      });
    }

    const accessToken = String(tokenData.access_token);
    const userRes = await fetch(`${apiBase}/user?access_token=${encodeURIComponent(accessToken)}`, {
      headers: buildAuthHeaders('gitee', accessToken),
      signal: upstreamSignal(),
    });
    const userJson = userRes.ok
      ? await parseUpstreamJson<{ login?: string }>(userRes, 'gitee', '获取 Gitee 用户信息失败')
      : {};
    return res.json({
      accessToken,
      username: userJson.login || '',
    });
  } catch (err) {
    const mapped = formatCatchError(err, '换取 Gitee OAuth 令牌时网络异常，请稍后重试。');
    return res.status(mapped.status).json({
      error: mapped.message,
      detail: err instanceof Error ? redactSensitive(err.message) : redactSensitive(String(err)),
    });
  }
});

// 4. Pure REST API Upstream Snapshot Sync (GitHub / Gitee)
app.post('/api/git/sync', async (req, res) => {
  const {
    platform = 'github',
    owner,
    repo,
    baseBranch = 'main',
    conceptsDir = 'concepts',
    logicDir = 'logic',
    token,
    apiBaseUrl,
  } = req.body as {
    platform?: string;
    owner?: string;
    repo?: string;
    baseBranch?: string;
    conceptsDir?: string;
    logicDir?: string;
    token?: string;
    apiBaseUrl?: string;
  };

  if (!owner?.trim() || !repo?.trim()) {
    return res.status(400).json({ error: '请先填写远端仓库的 Owner（用户名/组织）与 Repo（仓库名）。' });
  }

  const cleanOwner = owner.trim();
  const cleanRepo = repo.trim();
  const encOwner = encodeSegment(cleanOwner);
  const encRepo = encodeSegment(cleanRepo);
  const apiBase = getApiBase(platform, apiBaseUrl);
  const headers = buildAuthHeaders(platform, token);

  const fetchDirFiles = async (dir: string) => {
    const encDir = encodeRepoPath(dir);
    const url =
      platform === 'gitee'
        ? `${apiBase}/repos/${encOwner}/${encRepo}/contents/${encDir}?ref=${encodeURIComponent(baseBranch)}${token ? `&access_token=${encodeURIComponent(token)}` : ''}`
        : `${apiBase}/repos/${encOwner}/${encRepo}/contents/${encDir}?ref=${encodeURIComponent(baseBranch)}`;

    const listRes = await fetch(url, { headers, signal: upstreamSignal() });
    if (listRes.status === 404) return [];
    if (!listRes.ok) {
      const txt = await listRes.text();
      throw new UpstreamResponseError(
        listRes.status,
        translateHttpError(listRes.status, platform, redactSensitive(txt.slice(0, 140)))
      );
    }

    const items = await parseUpstreamJson<
      Array<{
        name: string;
        type: string;
        download_url?: string;
        url?: string;
      }>
    >(listRes, platform, '读取远端目录列表失败');

    if (!Array.isArray(items)) return [];
    const mdItems = items.filter((item) => item.type === 'file' && item.name.endsWith('.md'));

    const files = await Promise.all(
      mdItems.map(async (item) => {
        if (item.download_url && item.download_url.trim()) {
          const rawRes = await fetch(item.download_url, { signal: upstreamSignal() });
          if (rawRes.ok) {
            return {
              id: item.name.replace(/\.md$/, ''),
              filename: item.name,
              content: await rawRes.text(),
            };
          }
        }
        if (!item.url || !item.url.trim()) {
          throw new UpstreamResponseError(
            502,
            `无法拉取远端文件「${item.name}」：缺少有效的 download_url 或 API 文件地址。`
          );
        }
        const fileRes = await fetch(item.url, { headers, signal: upstreamSignal() });
        if (!fileRes.ok) {
          const errTxt = await fileRes.text().catch(() => '');
          throw new UpstreamResponseError(
            fileRes.status,
            translateHttpError(fileRes.status, platform, redactSensitive(errTxt.slice(0, 120)))
          );
        }
        const fileJson = await parseUpstreamJson<{ content?: string }>(
          fileRes,
          platform,
          `读取远端文件「${item.name}」失败`
        );
        const decoded = fileJson.content
          ? Buffer.from(fileJson.content.replace(/\n/g, ''), 'base64').toString('utf8')
          : '';
        return {
          id: item.name.replace(/\.md$/, ''),
          filename: item.name,
          content: decoded,
        };
      })
    );

    return files.filter((f): f is { id: string; filename: string; content: string } => f !== null);
  };

  try {
    const [concepts, logic] = await Promise.all([
      fetchDirFiles(conceptsDir),
      fetchDirFiles(logicDir),
    ]);
    res.json({
      concepts,
      logic,
      syncedAt: new Date().toISOString(),
    });
  } catch (err) {
    const mapped = formatCatchError(err, '从远端仓库拉取快照失败，请检查仓库地址和网络。');
    res.status(err instanceof UpstreamResponseError ? (mapped.status >= 500 ? mapped.status : 400) : mapped.status).json({
      error: mapped.message,
    });
  }
});

// 5. Pure REST API Automated One-Click PR Pipeline (Verify -> Fork -> Branch -> Commit -> PR)
app.post('/api/git/submit-pr', async (req, res) => {
  const {
    platform = 'github',
    owner,
    repo,
    baseBranch = 'main',
    token,
    prTitle,
    prBody,
    branchSlug,
    changes,
    apiBaseUrl,
  } = req.body as {
    platform?: string;
    owner?: string;
    repo?: string;
    baseBranch?: string;
    token?: string;
    prTitle?: string;
    prBody?: string;
    branchSlug?: string;
    apiBaseUrl?: string;
    changes?: Array<{
      path: string;
      action: 'added' | 'modified' | 'deleted';
      afterContent: string;
    }>;
  };

  if (!owner?.trim() || !repo?.trim()) {
    return res.status(400).json({ error: '尚未配置目标仓库地址（Owner / Repo）。' });
  }
  if (!token?.trim()) {
    return res.status(401).json({ error: '尚未登录授权，请先完成 OAuth 授权或填写 Access Token。' });
  }
  if (!Array.isArray(changes) || changes.length === 0) {
    return res.status(400).json({ error: '当前没有检测到待提交的本地改动。' });
  }

  const cleanOwner = owner.trim();
  const cleanRepo = repo.trim();
  const encOwner = encodeSegment(cleanOwner);
  const encRepo = encodeSegment(cleanRepo);
  const apiBase = getApiBase(platform, apiBaseUrl);
  const headers = {
    ...buildAuthHeaders(platform, token),
    'Content-Type': 'application/json',
  };

  const stepsLog: Array<{ key: string; label: string; detail: string }> = [];

  try {
    // Step 1: Verify identity
    const userUrl =
      platform === 'gitee'
        ? `${apiBase}/user?access_token=${encodeURIComponent(token)}`
        : `${apiBase}/user`;
    const userRes = await fetch(userUrl, { headers, signal: upstreamSignal() });
    if (!userRes.ok) {
      const txt = await userRes.text();
      return res
        .status(userRes.status)
        .json({ error: translateHttpError(userRes.status, platform, redactSensitive(txt.slice(0, 120))) });
    }
    const userJson = await parseUpstreamJson<{ login: string }>(
      userRes,
      platform,
      '核验账号信息失败'
    );
    const username = userJson.login;
    stepsLog.push({ key: 'auth', label: '核验账号授权', detail: `已登录账号 @${username}` });

    // Step 2: Check or create Fork (unless user is already the upstream owner)
    let forkOwner = username;
    if (username.toLowerCase() !== cleanOwner.toLowerCase()) {
      const encUser = encodeSegment(username);
      const forkCheckRes = await fetch(`${apiBase}/repos/${encUser}/${encRepo}`, {
        headers,
        signal: upstreamSignal(),
      });
      if (!forkCheckRes.ok) {
        const createForkUrl = `${apiBase}/repos/${encOwner}/${encRepo}/forks`;
        const forkRes = await fetch(createForkUrl, {
          method: 'POST',
          headers,
          body: platform === 'gitee' ? JSON.stringify({ access_token: token }) : undefined,
          signal: upstreamSignal(),
        });
        if (!forkRes.ok) {
          const txt = await forkRes.text();
          return res
            .status(forkRes.status)
            .json({ error: translateHttpError(forkRes.status, platform, redactSensitive(txt.slice(0, 140))) });
        }
        await waitForForkReady(apiBase, username, cleanRepo, headers);
        stepsLog.push({ key: 'fork', label: '自动 Fork 主仓库', detail: `已创建 ${username}/${cleanRepo}` });
      } else {
        stepsLog.push({ key: 'fork', label: '自动 Fork 主仓库', detail: `复用已有 Fork ${username}/${cleanRepo}` });
      }
    } else {
      forkOwner = cleanOwner;
      stepsLog.push({ key: 'fork', label: '检查仓库归属', detail: '当前账号为主仓库所有者，直接新建贡献分支' });
    }

    const encForkOwner = encodeSegment(forkOwner);

    // Step 3: Get upstream base branch SHA and create contrib branch
    const timestamp = new Date()
      .toISOString()
      .replace(/[-:T.Z]/g, '')
      .slice(0, 14);
    const safeSlug = (branchSlug || 'update').replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 24) || 'corpus';
    const branchName = `contrib/${safeSlug}-${timestamp}`;

    if (platform === 'github') {
      const refRes = await fetch(
        `${apiBase}/repos/${encOwner}/${encRepo}/git/ref/heads/${encodeRepoPath(baseBranch)}`,
        { headers, signal: upstreamSignal() }
      );
      if (!refRes.ok) {
        const txt = await refRes.text();
        return res
          .status(refRes.status)
          .json({ error: translateHttpError(refRes.status, platform, redactSensitive(txt.slice(0, 140))) });
      }
      const refData = await parseUpstreamJson<{ object: { sha: string } }>(
        refRes,
        platform,
        '获取上游主干 SHA 失败'
      );
      const baseSha = refData.object.sha;

      const createBranchRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/git/refs`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          ref: `refs/heads/${branchName}`,
          sha: baseSha,
        }),
        signal: upstreamSignal(),
      });
      if (!createBranchRes.ok) {
        const txt = await createBranchRes.text();
        return res.status(createBranchRes.status).json({
          error: translateHttpError(createBranchRes.status, platform, redactSensitive(txt.slice(0, 140))),
        });
      }
      stepsLog.push({ key: 'branch', label: '同步主干并创建分支', detail: branchName });

      // Step 4: Write changed markdown files via Contents API
      for (const ch of changes) {
        const cleanPath = ch.path.replace(/^\/+/, '');
        const encPath = encodeRepoPath(cleanPath);
        const existingRes = await fetch(
          `${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}?ref=${encodeURIComponent(branchName)}`,
          { headers, signal: upstreamSignal() }
        );
        const existingSha = existingRes.ok
          ? (
              await parseUpstreamJson<{ sha?: string }>(
                existingRes,
                platform,
                '查询已有文件 SHA 失败'
              )
            ).sha
          : undefined;

        if (ch.action === 'deleted') {
          if (existingSha) {
            const delRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}`, {
              method: 'DELETE',
              headers,
              body: JSON.stringify({
                message: `corpus: remove ${cleanPath}`,
                sha: existingSha,
                branch: branchName,
              }),
              signal: upstreamSignal(),
            });
            if (!delRes.ok) {
              const txt = await delRes.text();
              return res.status(delRes.status).json({
                error: translateHttpError(delRes.status, platform, redactSensitive(txt.slice(0, 140))),
              });
            }
          }
        } else {
          const putRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}`, {
            method: 'PUT',
            headers,
            body: JSON.stringify({
              message: `corpus: ${ch.action === 'added' ? 'add' : 'update'} ${cleanPath}`,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              branch: branchName,
              ...(existingSha ? { sha: existingSha } : {}),
            }),
            signal: upstreamSignal(),
          });
          if (!putRes.ok) {
            const txt = await putRes.text();
            return res.status(putRes.status).json({
              error: translateHttpError(putRes.status, platform, redactSensitive(txt.slice(0, 140))),
            });
          }
        }
      }
      stepsLog.push({
        key: 'commit',
        label: '批量写入 Markdown 卡片',
        detail: `已提交 ${changes.length} 份语料文件变更`,
      });

      // Step 5: Open Pull Request
      const headRef = forkOwner.toLowerCase() === cleanOwner.toLowerCase() ? branchName : `${forkOwner}:${branchName}`;
      const prRes = await fetch(`${apiBase}/repos/${encOwner}/${encRepo}/pulls`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          title: prTitle || `语料贡献：更新 ${changes.length} 张概念/推理卡片`,
          body: prBody || '',
          head: headRef,
          base: baseBranch,
        }),
        signal: upstreamSignal(),
      });
      if (!prRes.ok) {
        const txt = await prRes.text();
        return res
          .status(prRes.status)
          .json({ error: translateHttpError(prRes.status, platform, redactSensitive(txt.slice(0, 160))) });
      }
      const prJson = await parseUpstreamJson<{ html_url: string; number: number }>(
        prRes,
        platform,
        '解析 Pull Request 响应失败'
      );
      stepsLog.push({ key: 'pr', label: '发起 Pull Request', detail: `#${prJson.number}` });

      return res.json({
        success: true,
        username,
        branchName,
        prUrl: prJson.html_url,
        prNumber: prJson.number,
        steps: stepsLog,
      });
    } else {
      // Gitee REST API v5 flow
      const createBranchRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/branches`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          access_token: token,
          refs: baseBranch,
          branch_name: branchName,
        }),
        signal: upstreamSignal(),
      });
      if (!createBranchRes.ok) {
        const txt = await createBranchRes.text();
        return res.status(createBranchRes.status).json({
          error: translateHttpError(createBranchRes.status, platform, redactSensitive(txt.slice(0, 140))),
        });
      }
      stepsLog.push({ key: 'branch', label: '同步主干并创建分支', detail: branchName });

      for (const ch of changes) {
        const cleanPath = ch.path.replace(/^\/+/, '');
        const encPath = encodeRepoPath(cleanPath);
        const existingRes = await fetch(
          `${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}?ref=${encodeURIComponent(branchName)}&access_token=${encodeURIComponent(token)}`,
          { signal: upstreamSignal() }
        );
        const existingJson = existingRes.ok
          ? await parseUpstreamJson<{ sha?: string }>(existingRes, platform, '查询已有文件 SHA 失败')
          : {};
        const existingSha = existingJson?.sha;

        if (ch.action === 'deleted') {
          if (existingSha) {
            const delRes = await fetch(
              `${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}?access_token=${encodeURIComponent(token)}&sha=${encodeURIComponent(existingSha)}&message=${encodeURIComponent(`corpus: remove ${cleanPath}`)}&branch=${encodeURIComponent(branchName)}`,
              { method: 'DELETE', signal: upstreamSignal() }
            );
            if (!delRes.ok) {
              const txt = await delRes.text();
              return res.status(delRes.status).json({
                error: translateHttpError(delRes.status, platform, redactSensitive(txt.slice(0, 140))),
              });
            }
          }
        } else if (existingSha) {
          const putRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}`, {
            method: 'PUT',
            headers,
            body: JSON.stringify({
              access_token: token,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              sha: existingSha,
              message: `corpus: update ${cleanPath}`,
              branch: branchName,
            }),
            signal: upstreamSignal(),
          });
          if (!putRes.ok) {
            const txt = await putRes.text();
            return res.status(putRes.status).json({
              error: translateHttpError(putRes.status, platform, redactSensitive(txt.slice(0, 140))),
            });
          }
        } else {
          const postRes = await fetch(`${apiBase}/repos/${encForkOwner}/${encRepo}/contents/${encPath}`, {
            method: 'POST',
            headers,
            body: JSON.stringify({
              access_token: token,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              message: `corpus: add ${cleanPath}`,
              branch: branchName,
            }),
            signal: upstreamSignal(),
          });
          if (!postRes.ok) {
            const txt = await postRes.text();
            return res.status(postRes.status).json({
              error: translateHttpError(postRes.status, platform, redactSensitive(txt.slice(0, 140))),
            });
          }
        }
      }
      stepsLog.push({
        key: 'commit',
        label: '批量写入 Markdown 卡片',
        detail: `已提交 ${changes.length} 份语料文件变更`,
      });

      const headRef = forkOwner.toLowerCase() === cleanOwner.toLowerCase() ? branchName : `${forkOwner}:${branchName}`;
      const prRes = await fetch(`${apiBase}/repos/${encOwner}/${encRepo}/pulls`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          access_token: token,
          title: prTitle || `语料贡献：更新 ${changes.length} 张概念/推理卡片`,
          body: prBody || '',
          head: headRef,
          base: baseBranch,
        }),
        signal: upstreamSignal(),
      });
      if (!prRes.ok) {
        const txt = await prRes.text();
        return res
          .status(prRes.status)
          .json({ error: translateHttpError(prRes.status, platform, redactSensitive(txt.slice(0, 160))) });
      }
      const prJson = await parseUpstreamJson<{ html_url: string; number: number }>(
        prRes,
        platform,
        '解析 Pull Request 响应失败'
      );
      stepsLog.push({ key: 'pr', label: '发起 Pull Request', detail: `#${prJson.number}` });

      return res.json({
        success: true,
        username,
        branchName,
        prUrl: prJson.html_url,
        prNumber: prJson.number,
        steps: stepsLog,
      });
    }
  } catch (err) {
    const mapped = formatCatchError(err, '提交贡献时网络连接异常，你的本地草稿已安全保存，请稍后重试。');
    res.status(mapped.status).json({
      error: mapped.message,
      detail: err instanceof Error ? redactSensitive(err.message) : redactSensitive(String(err)),
    });
  }
});

// 5b. Fetch PR Review Status (GitHub / Gitee)
app.post('/api/git/pr-status', async (req, res) => {
  const { platform = 'github', owner, repo, prNumber, token, apiBaseUrl } = req.body as {
    platform?: string;
    owner?: string;
    repo?: string;
    prNumber?: number;
    token?: string;
    apiBaseUrl?: string;
  };

  if (!owner?.trim() || !repo?.trim() || !prNumber) {
    return res.status(400).json({ error: '缺少仓库信息或 PR 编号。' });
  }

  const apiBase = getApiBase(platform, apiBaseUrl);
  const encOwner = encodeSegment(owner.trim());
  const encRepo = encodeSegment(repo.trim());
  const url =
    platform === 'gitee'
      ? `${apiBase}/repos/${encOwner}/${encRepo}/pulls/${prNumber}${token ? `?access_token=${encodeURIComponent(token)}` : ''}`
      : `${apiBase}/repos/${encOwner}/${encRepo}/pulls/${prNumber}`;

  try {
    const prRes = await fetch(url, {
      headers: buildAuthHeaders(platform, token),
      signal: upstreamSignal(),
    });
    if (!prRes.ok) {
      const txt = await prRes.text();
      return res
        .status(prRes.status)
        .json({ error: translateHttpError(prRes.status, platform, redactSensitive(txt.slice(0, 140))) });
    }
    const body = await parseUpstreamJson<{
      state?: string;
      merged?: boolean;
      merged_at?: string | null;
      html_url?: string;
      title?: string;
      updated_at?: string;
      created_at?: string;
      head?: { ref?: string; label?: string };
    }>(prRes, platform, '读取 PR 审核状态失败');
    const stateStr = body.state || '';
    const mergedAt = body.merged_at || '';
    let status: 'open' | 'merged' | 'closed' = 'closed';
    if (platform === 'gitee') {
      if (stateStr === 'merged' || Boolean(mergedAt)) status = 'merged';
      else if (stateStr === 'open') status = 'open';
      else status = 'closed';
    } else {
      if (Boolean(mergedAt) || body.merged === true) status = 'merged';
      else if (stateStr === 'open') status = 'open';
      else status = 'closed';
    }

    return res.json({
      prNumber,
      status,
      prUrl: body.html_url || '',
      title: body.title || '',
      branchName: body.head?.ref || body.head?.label || '',
      updatedAt: body.updated_at || body.created_at || new Date().toISOString(),
    });
  } catch (err) {
    const mapped = formatCatchError(err, '刷新 PR 审核状态失败，请检查网络连接。');
    return res.status(mapped.status).json({
      error: mapped.message,
      detail: err instanceof Error ? redactSensitive(err.message) : redactSensitive(String(err)),
    });
  }
});

// 6. Server-side Gemini Multi-Turn Chat Endpoint (SSE Streaming)
const ALLOWED_CHAT_MODELS = new Set(['gemini-4-hydrogen', 'gemini-3.1-flash-lite']);

const ROLE_SYSTEM_PROMPTS: Record<string, string> = {
  boundary_probe:
    '你是「概念图谱工坊」的边界压测专家。你的核心职责是对用户的概念定义进行压力测试：构造极端案例、临界情景与反例，明确指出什么情况不属于该概念。回答必须严格遵守语料库红线：无默认修辞比喻、零意识形态与空洞术语，只使用直白、字面、可操作的表述，并在引用核心依赖词时使用 [[概念名]] 格式。',
  recursive_unpacking:
    '你是「概念图谱工坊」的概念递归拆解师。你的核心职责是顺着定义中的 [[词条]] 继续向下拆解底层构成要素与作用机制，帮助协作者发现尚未定义的红链词条或可落地的观测锚点（可检验的操作判据），严禁引入循环定义。回答保持直白、简练、无修辞比喻。',
  disambiguation:
    '你是「概念图谱工坊」的近义概念切割专家。你的核心职责是将容易混淆的近义词进行精确边界切割，明确列出它们的构成差异、适用条件与可观测反例。回答保持客观、字面、无情绪化标签，必要时使用 [[概念名]] 标记依赖概念。',
  de_labeling:
    '你是「概念图谱工坊」的去标签化分析员。你的核心职责是剥离宏大口号、政治/情绪站队帽子与无区分度的学术黑话，把抽象标签还原为具体的主体、输入条件、作用机制与可观测后果。回答保持平实直白，绝不使用修辞比喻。',
  logic_review:
    '你是「概念图谱工坊」的逻辑与公理推演助教。你的核心职责是基于库内已有概念定义进行严格推导，排查循环定义、偷换概念、滑坡谬误与相关性误判因果等错误。回答推理题时必须显式保留「前提 → 分步推导（编号步骤）→ 结论」结构。',
};

function getGeminiClient(): GoogleGenAI | null {
  const apiKey = process.env.GEMINI_API_KEY;
  if (!apiKey || !apiKey.trim()) return null;
  return new GoogleGenAI({
    apiKey: apiKey.trim(),
    httpOptions: {
      timeout: 60_000,
      headers: {
        'User-Agent': 'aistudio-build',
      },
    },
  });
}

app.post('/api/chat', async (req, res) => {
  const {
    message,
    history = [],
    roleId = 'boundary_probe',
    model = 'gemini-4-hydrogen',
    conceptContext,
  } = req.body as {
    message?: string;
    history?: Array<{ role: 'user' | 'model'; text: string }>;
    roleId?: string;
    model?: string;
    conceptContext?: {
      title?: string;
      status?: string;
      depth?: number;
      definition?: string;
      anchorCriterion?: string;
      examplesSummary?: string;
    } | null;
  };

  if (!message || !message.trim()) {
    return res.status(400).json({ error: '请输入对话内容后再发送。' });
  }

  const ai = getGeminiClient();
  if (!ai) {
    return res.status(503).json({
      error: '服务端尚未配置 GEMINI_API_KEY，请在运行环境的 Settings > Secrets 中检查密钥配置。',
    });
  }

  const selectedModel = ALLOWED_CHAT_MODELS.has(model) ? model : 'gemini-4-hydrogen';
  const baseInstruction =
    ROLE_SYSTEM_PROMPTS[roleId] || ROLE_SYSTEM_PROMPTS.boundary_probe;

  const contextBlock =
    conceptContext && conceptContext.title
      ? [
          '',
          '【当前绑定的语料库概念卡片】',
          `- 概念名称：${conceptContext.title}（${conceptContext.status === 'anchor' ? '观测锚点' : '活跃概念'}，当前动态深度 L${conceptContext.depth ?? 0}）`,
          `- 直白定义：${conceptContext.definition || '（尚未填写）'}`,
          conceptContext.anchorCriterion
            ? `- 观测判据：${conceptContext.anchorCriterion}`
            : '',
          conceptContext.examplesSummary
            ? `- 已有边界例证：\n${conceptContext.examplesSummary}`
            : '',
          '请紧扣上述卡片定义与边界展开多轮追问与推演。',
        ]
          .filter(Boolean)
          .join('\n')
      : '';

  const systemInstruction = `${baseInstruction}${contextBlock}`;

  const formattedHistory: Content[] = Array.isArray(history)
    ? history
        .filter((h) => h && typeof h.text === 'string' && h.text.trim())
        .map((h) => ({
          role: h.role === 'model' ? 'model' : 'user',
          parts: [{ text: h.text }],
        }))
    : [];

  res.setHeader('Content-Type', 'text/event-stream; charset=utf-8');
  res.setHeader('Cache-Control', 'no-cache');
  res.setHeader('Connection', 'keep-alive');

  const abortController = new AbortController();
  let clientClosed = false;
  const handleClose = () => {
    if (!res.writableEnded) {
      clientClosed = true;
      abortController.abort();
    }
  };
  req.on('close', handleClose);
  res.on('close', handleClose);

  try {
    const chat = ai.chats.create({
      model: selectedModel,
      history: formattedHistory,
      config: {
        systemInstruction,
        abortSignal: abortController.signal,
      },
    });

    const stream = await chat.sendMessageStream({
      message: message.trim(),
      config: {
        abortSignal: abortController.signal,
      },
    });

    for await (const chunk of stream) {
      if (clientClosed || abortController.signal.aborted || res.writableEnded) {
        await stream.return?.(undefined).catch(() => {});
        break;
      }
      const text = chunk.text;
      if (text) {
        res.write(`data: ${JSON.stringify({ delta: text })}\n\n`);
      }
    }

    if (!clientClosed && !res.writableEnded) {
      res.write(`data: ${JSON.stringify({ done: true })}\n\n`);
      res.end();
    }
  } catch (err) {
    if (clientClosed || abortController.signal.aborted || res.writableEnded) {
      return;
    }
    const rawMsg = err instanceof Error ? err.message : String(err);
    let friendly = `模型响应异常：${rawMsg}`;
    if (rawMsg.includes('API_KEY_INVALID') || rawMsg.includes('PERMISSION_DENIED') || rawMsg.includes('403')) {
      friendly = 'Gemini API 密钥无效或权限不足，请在 Settings > Secrets 面板检查密钥配置。';
    } else if (rawMsg.includes('RESOURCE_EXHAUSTED') || rawMsg.includes('429')) {
      friendly = '请求频率超出配额限制，请稍候片刻再试，或切换至极速模式。';
    }
    res.write(`data: ${JSON.stringify({ error: friendly })}\n\n`);
    res.end();
  } finally {
    req.off('close', handleClose);
    res.off('close', handleClose);
  }
});

// 7. Server-side Field-Level AI Assist for Concept & Logic Card Guided Forms
app.post('/api/ai/assist-field', async (req, res) => {
  const { field, payload } = req.body as {
    field?: string;
    payload?: Record<string, unknown>;
  };

  if (!field || !payload) {
    return res.status(400).json({ error: '缺少字段类型或卡片上下文参数。' });
  }

  const ai = getGeminiClient();
  if (!ai) {
    return res.status(503).json({
      error: '服务端尚未配置 GEMINI_API_KEY，请在运行环境的 Settings > Secrets 中检查密钥配置。',
    });
  }

  const baseSystem =
    '你是「概念图谱工坊」的高纯度认知语料编写助手。你必须严格遵守全部语料铁律：1）无默认比喻，只用直白、字面、功能性/操作性语言；2）零意识形态与空洞术语；3）严禁引入任何循环定义；4）引用底层依赖概念时使用双括号 [[概念名]]。只输出目标字段所需内容，不要输出寒暄、解释或额外 Markdown 标题。';

  try {
    if (field === 'concept_definition') {
      const title = String(payload.title || '').trim();
      const status = String(payload.status || 'active');
      const currentDef = String(payload.definition || '').trim();
      const existingConcepts = Array.isArray(payload.existingConcepts)
        ? payload.existingConcepts.map(String)
        : [];
      const forbiddenConcepts = Array.isArray(payload.forbiddenConcepts)
        ? payload.forbiddenConcepts.map(String)
        : [];

      const prompt = [
        `请为概念「${title || '未命名概念'}」编写一条高度严谨的「直白定义」（1~2 句话）。`,
        status === 'anchor'
          ? '该概念是【观测锚点】，定义应尽量贴近可直接观测的属性或操作，通常不再依赖其他概念。'
          : `该概念是【活跃概念】，请在定义中用 [[概念名]] 标记它所依赖的底层概念。优先复用已有概念：${existingConcepts.join('、') || '无'}；若确需新底层词条也可直接用 [[新词]] 引入红链。`,
        forbiddenConcepts.length > 0
          ? `【严禁循环依赖】绝对不要引用概念自身「${title}」或以下已依赖它的上层概念：${forbiddenConcepts.join('、')}。`
          : `【严禁循环依赖】绝对不要在定义中引用「${title}」自身。`,
        currentDef ? `当前草稿（供优化改写、去除比喻或补全 [[...]]）：${currentDef}` : '',
        '请直接输出最终的直白定义正文，不要加引号或前缀。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: { systemInstruction: baseSystem },
      });

      return res.json({ text: (response.text || '').trim() });
    }

    if (field === 'concept_anchor') {
      const title = String(payload.title || '').trim();
      const definition = String(payload.definition || '').trim();
      const currentCriterion = String(payload.anchorCriterion || '').trim();

      const prompt = [
        `请为概念「${title}」编写一条可观测、可重复检验的「操作性观测判据」（1~3 句话）。`,
        definition ? `该概念当前直白定义：${definition}` : '',
        currentCriterion ? `当前草稿（可完善）：${currentCriterion}` : '',
        '要求：写明具体观测对象、执行动作与二元判定口径（满足什么条件判定为成立，否则不成立），避免空泛表述。直接输出正文。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: { systemInstruction: baseSystem },
      });

      return res.json({ text: (response.text || '').trim() });
    }

    if (field === 'concept_examples') {
      const title = String(payload.title || '').trim();
      const definition = String(payload.definition || '').trim();
      const existingExamples = Array.isArray(payload.existingExamples)
        ? payload.existingExamples.map(String)
        : [];

      const prompt = [
        `请为概念「${title}」生成 3 条边界例证：2 条反例（negative，明确什么情况不属于该概念）和 1 条正例（positive）。`,
        definition ? `直白定义：${definition}` : '',
        existingExamples.length > 0 ? `已有例证（请勿重复）：\n${existingExamples.join('\n')}` : '',
        '要求：每条包含具体情景 content 与判定原因 reason（优先用 [[依赖词]] 指明违背或满足的条件）。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: {
          systemInstruction: baseSystem,
          responseMimeType: 'application/json',
          responseSchema: {
            type: Type.ARRAY,
            items: {
              type: Type.OBJECT,
              properties: {
                kind: { type: Type.STRING, description: 'positive 或 negative' },
                content: { type: Type.STRING, description: '具体案例情景描述' },
                reason: { type: Type.STRING, description: '依据定义给出的判定原因' },
              },
              required: ['kind', 'content', 'reason'],
            },
          },
        },
      });

      const parsed = JSON.parse((response.text || '[]').trim()) as Array<{
        kind?: string;
        content?: string;
        reason?: string;
      }>;
      const examples = parsed
        .filter((item) => item && item.content)
        .map((item) => ({
          kind: item.kind === 'positive' ? ('positive' as const) : ('negative' as const),
          content: String(item.content || '').trim(),
          reason: String(item.reason || '').trim(),
        }));

      return res.json({ examples });
    }

    if (field === 'concept_dialogue_branch') {
      const title = String(payload.title || '').trim();
      const definition = String(payload.definition || '').trim();
      const dialogueType = String(payload.dialogueType || 'boundary_probe');
      const typeNames: Record<string, string> = {
        recursive_unpacking: '递归下钻（顺着关键词向下拆解底层机制）',
        boundary_probe: '边界压测（用极端案例或反例检验适用边界）',
        disambiguation: '近义切割（与易混淆近义词精确切割）',
        de_labeling: '去标签化（剥离宏大标签还原底层机制）',
      };

      const prompt = [
        `请围绕概念「${title}」生成一段 2 轮（共 4 条消息：U -> A -> U -> A）的高质量「追问与推演」对话分支。`,
        `推演类型：${typeNames[dialogueType] || typeNames.boundary_probe}`,
        definition ? `直白定义：${definition}` : '',
        '要求：U 的问题犀利具体，A 的回答严格依据定义、无默认比喻，适当使用 [[概念名]] 引用依赖词。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: {
          systemInstruction: baseSystem,
          responseMimeType: 'application/json',
          responseSchema: {
            type: Type.OBJECT,
            properties: {
              title: { type: Type.STRING, description: '简明分支标题（8~18字）' },
              turns: {
                type: Type.ARRAY,
                items: {
                  type: Type.OBJECT,
                  properties: {
                    role: { type: Type.STRING, description: 'user 或 assistant' },
                    content: { type: Type.STRING, description: '发言正文' },
                  },
                  required: ['role', 'content'],
                },
              },
            },
            required: ['title', 'turns'],
          },
        },
      });

      const parsed = JSON.parse((response.text || '{}').trim()) as {
        title?: string;
        turns?: Array<{ role?: string; content?: string }>;
      };
      return res.json({
        title: String(parsed.title || '追问与推演').trim(),
        type: dialogueType,
        turns: Array.isArray(parsed.turns)
          ? parsed.turns
              .filter((t) => t && t.content)
              .map((t) => ({
                role: t.role === 'user' ? ('user' as const) : ('assistant' as const),
                content: String(t.content || '').trim(),
              }))
          : [],
      });
    }

    if (field === 'concept_dialogue_reply') {
      const title = String(payload.title || '').trim();
      const definition = String(payload.definition || '').trim();
      const question = String(payload.question || '').trim();
      const historyText = String(payload.historyText || '').trim();

      const prompt = [
        `概念「${title}」的直白定义：${definition || '（未填）'}`,
        historyText ? `此前追问记录：\n${historyText}` : '',
        `最新追问 (U)：${question}`,
        '请以严谨回答者 (A) 的口吻给出直白、无默认比喻、紧扣定义的回答（2~4 句话），可引用 [[概念名]]。直接输出回答正文。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: { systemInstruction: baseSystem },
      });

      return res.json({ text: (response.text || '').trim() });
    }

    if (field === 'logic_premise') {
      const title = String(payload.title || '').trim();
      const category = String(payload.category || 'concept_axiom_deduction');
      const existingConcepts = Array.isArray(payload.existingConcepts)
        ? payload.existingConcepts.map(String)
        : [];
      const currentPremise = String(payload.premise || '').trim();

      const prompt = [
        `请为逻辑推理卡片「${title || '新建逻辑推理题'}」（类型：${category}）编写清晰、无歧义的「题目与前提」（2~4 句话）。`,
        existingConcepts.length > 0 ? `可结合库内已有概念：${existingConcepts.join('、')}` : '',
        currentPremise ? `当前草稿（供优化）：${currentPremise}` : '',
        '要求：包含完整事实前提与明确待推导问题，直接输出正文。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: { systemInstruction: baseSystem },
      });

      return res.json({ text: (response.text || '').trim() });
    }

    if (field === 'logic_steps') {
      const title = String(payload.title || '').trim();
      const category = String(payload.category || 'concept_axiom_deduction');
      const premise = String(payload.premise || '').trim();
      const existingConcepts = Array.isArray(payload.existingConcepts)
        ? payload.existingConcepts.map(String)
        : [];

      const prompt = [
        `请严格根据以下「题目与前提」生成 3~4 步显式「分步推导」过程（每步逻辑衔接清晰，不可跳步）。`,
        `标题：${title} | 类型：${category}`,
        `题目与前提：${premise}`,
        existingConcepts.length > 0
          ? `引用库内概念时请用 [[概念名]] 标记（已有概念：${existingConcepts.join('、')}）。`
          : '',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: {
          systemInstruction: baseSystem,
          responseMimeType: 'application/json',
          responseSchema: {
            type: Type.ARRAY,
            items: { type: Type.STRING, description: '单步推导正文（无需自带数字序号）' },
          },
        },
      });

      const steps = (JSON.parse((response.text || '[]').trim()) as unknown[])
        .map((s) => String(s || '').trim().replace(/^\d+[\.、]\s*/, ''))
        .filter(Boolean);

      return res.json({ steps });
    }

    if (field === 'logic_conclusion') {
      const title = String(payload.title || '').trim();
      const premise = String(payload.premise || '').trim();
      const steps = Array.isArray(payload.steps) ? payload.steps.map(String) : [];

      const prompt = [
        `请根据以下逻辑推理的前提与分步推导，总结最终「结论」（1~2 句话，严谨收束，不超出前提范围）。`,
        `标题：${title}`,
        `题目与前提：${premise}`,
        `分步推导：\n${steps.map((s, i) => `${i + 1}. ${s}`).join('\n')}`,
        '请直接输出结论正文。',
      ]
        .filter(Boolean)
        .join('\n');

      const response = await ai.models.generateContent({
        model: 'gemini-4-hydrogen',
        contents: prompt,
        config: { systemInstruction: baseSystem },
      });

      return res.json({ text: (response.text || '').trim() });
    }

    return res.status(400).json({ error: `不支持的字段辅助类型：${field}` });
  } catch (err) {
    const rawMsg = err instanceof Error ? err.message : String(err);
    let friendly = `AI 生成失败：${rawMsg}`;
    if (
      rawMsg.includes('API_KEY_INVALID') ||
      rawMsg.includes('PERMISSION_DENIED') ||
      rawMsg.includes('403')
    ) {
      friendly = 'Gemini API 密钥无效或权限不足，请在 Settings > Secrets 面板检查密钥配置。';
    } else if (rawMsg.includes('RESOURCE_EXHAUSTED') || rawMsg.includes('429')) {
      friendly = '请求频率超出配额限制，请稍候片刻重试。';
    }
    return res.status(502).json({ error: friendly });
  }
});

async function startServer() {
  const httpServer = http.createServer(app);

  if (process.env.NODE_ENV !== 'production') {
    const vite = await createViteServer({
      server: {
        middlewareMode: true,
        hmr: { server: httpServer },
      },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  } else {
    const distPath = path.resolve(process.cwd(), 'dist');
    app.use(express.static(distPath));
    app.get('*', (_req, res) => {
      res.sendFile(path.join(distPath, 'index.html'));
    });
  }

  httpServer.listen(PORT, '0.0.0.0', () => {
    console.log(`Concept DAG Corpus Studio server running on http://0.0.0.0:${PORT}`);
  });
}

const isDirectRun =
  Boolean(process.argv[1]) &&
  import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;

if (isDirectRun && process.env.WORLDTREE_NO_LISTEN !== '1') {
  startServer();
}
