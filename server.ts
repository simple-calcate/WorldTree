import 'dotenv/config';
import { GoogleGenAI, type Content } from '@google/genai';
import express from 'express';
import fs from 'fs';
import http from 'http';
import path from 'path';
import { createServer as createViteServer } from 'vite';

const PORT = 3000;
const app = express();
app.use(express.json({ limit: '10mb' }));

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

function getApiBase(platform: string): string {
  return platform === 'gitee' ? 'https://gitee.com/api/v5' : 'https://api.github.com';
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
  const { clientId } = req.body as { clientId?: string };
  if (!clientId || !clientId.trim()) {
    return res.status(400).json({
      error: '请先填写 GitHub OAuth App 的 Client ID，或直接使用下方 Personal Access Token 授权。',
    });
  }

  try {
    const response = await fetch('https://github.com/login/device/code', {
      method: 'POST',
      headers: {
        Accept: 'application/json',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        client_id: clientId.trim(),
        scope: 'public_repo read:user',
      }),
    });

    const data = (await response.json()) as Record<string, unknown>;
    if (!response.ok || data.error) {
      return res.status(400).json({
        error: `获取 GitHub 设备配对码失败：${String(data.error_description || data.error || '请检查 Client ID 是否已开启 Device Flow')}`,
      });
    }

    res.json(data);
  } catch (err) {
    res.status(502).json({
      error: '无法连接 GitHub 授权服务器，请检查网络连接。',
      detail: err instanceof Error ? err.message : String(err),
    });
  }
});

// 3. GitHub OAuth Device Flow: Poll for Access Token
app.post('/api/github/device-token', async (req, res) => {
  const { clientId, deviceCode } = req.body as { clientId?: string; deviceCode?: string };
  if (!clientId || !deviceCode) {
    return res.status(400).json({ error: '缺少 Client ID 或设备配对凭证。' });
  }

  try {
    const response = await fetch('https://github.com/login/oauth/access_token', {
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
    });

    const data = (await response.json()) as Record<string, unknown>;
    if (data.access_token) {
      // Fetch username so UI displays friendly login identity
      const userRes = await fetch('https://api.github.com/user', {
        headers: buildAuthHeaders('github', String(data.access_token)),
      });
      const user = userRes.ok ? ((await userRes.json()) as { login?: string }) : {};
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
    res.status(502).json({
      error: '轮询 GitHub 授权状态时网络异常，请稍后重试。',
      detail: err instanceof Error ? err.message : String(err),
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
  } = req.body as {
    platform?: string;
    owner?: string;
    repo?: string;
    baseBranch?: string;
    conceptsDir?: string;
    logicDir?: string;
    token?: string;
  };

  if (!owner?.trim() || !repo?.trim()) {
    return res.status(400).json({ error: '请先填写远端仓库的 Owner（用户名/组织）与 Repo（仓库名）。' });
  }

  const apiBase = getApiBase(platform);
  const headers = buildAuthHeaders(platform, token);

  const fetchDirFiles = async (dir: string) => {
    const cleanDir = dir.replace(/^\/+|\/+$/g, '');
    const url =
      platform === 'gitee'
        ? `${apiBase}/repos/${owner}/${repo}/contents/${cleanDir}?ref=${encodeURIComponent(baseBranch)}${token ? `&access_token=${encodeURIComponent(token)}` : ''}`
        : `${apiBase}/repos/${owner}/${repo}/contents/${cleanDir}?ref=${encodeURIComponent(baseBranch)}`;

    const listRes = await fetch(url, { headers });
    if (listRes.status === 404) return [];
    if (!listRes.ok) {
      const txt = await listRes.text();
      throw new Error(translateHttpError(listRes.status, platform, txt.slice(0, 140)));
    }

    const items = (await listRes.json()) as Array<{
      name: string;
      type: string;
      download_url?: string;
      url?: string;
    }>;

    if (!Array.isArray(items)) return [];
    const mdItems = items.filter((item) => item.type === 'file' && item.name.endsWith('.md'));

    const files = await Promise.all(
      mdItems.map(async (item) => {
        if (item.download_url) {
          const rawRes = await fetch(item.download_url);
          if (rawRes.ok) {
            return {
              id: item.name.replace(/\.md$/, ''),
              filename: item.name,
              content: await rawRes.text(),
            };
          }
        }
        const fileRes = await fetch(item.url || '', { headers });
        if (!fileRes.ok) return null;
        const fileJson = (await fileRes.json()) as { content?: string };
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
    res.status(400).json({
      error: err instanceof Error ? err.message : '从远端仓库拉取快照失败，请检查仓库地址和网络。',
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
  } = req.body as {
    platform?: string;
    owner?: string;
    repo?: string;
    baseBranch?: string;
    token?: string;
    prTitle?: string;
    prBody?: string;
    branchSlug?: string;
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

  const apiBase = getApiBase(platform);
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
    const userRes = await fetch(userUrl, { headers });
    if (!userRes.ok) {
      const txt = await userRes.text();
      return res
        .status(userRes.status)
        .json({ error: translateHttpError(userRes.status, platform, txt.slice(0, 120)) });
    }
    const userJson = (await userRes.json()) as { login: string };
    const username = userJson.login;
    stepsLog.push({ key: 'auth', label: '核验账号授权', detail: `已登录账号 @${username}` });

    // Step 2: Check or create Fork (unless user is already the upstream owner)
    let forkOwner = username;
    if (username.toLowerCase() !== owner.trim().toLowerCase()) {
      const forkCheckRes = await fetch(`${apiBase}/repos/${username}/${repo}`, { headers });
      if (!forkCheckRes.ok) {
        const createForkUrl =
          platform === 'gitee'
            ? `${apiBase}/repos/${owner}/${repo}/forks`
            : `${apiBase}/repos/${owner}/${repo}/forks`;
        const forkRes = await fetch(createForkUrl, {
          method: 'POST',
          headers,
          body: platform === 'gitee' ? JSON.stringify({ access_token: token }) : undefined,
        });
        if (!forkRes.ok) {
          const txt = await forkRes.text();
          return res
            .status(forkRes.status)
            .json({ error: translateHttpError(forkRes.status, platform, txt.slice(0, 140)) });
        }
        // Brief pause for platform to initialize fork git refs
        await new Promise((r) => setTimeout(r, 2500));
        stepsLog.push({ key: 'fork', label: '自动 Fork 主仓库', detail: `已创建 ${username}/${repo}` });
      } else {
        stepsLog.push({ key: 'fork', label: '自动 Fork 主仓库', detail: `复用已有 Fork ${username}/${repo}` });
      }
    } else {
      forkOwner = owner.trim();
      stepsLog.push({ key: 'fork', label: '检查仓库归属', detail: '当前账号为主仓库所有者，直接新建贡献分支' });
    }

    // Step 3: Get upstream base branch SHA and create contrib branch
    const timestamp = new Date()
      .toISOString()
      .replace(/[-:T.Z]/g, '')
      .slice(0, 14);
    const safeSlug = (branchSlug || 'update').replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 24) || 'corpus';
    const branchName = `contrib/${safeSlug}-${timestamp}`;

    if (platform === 'github') {
      const refRes = await fetch(
        `${apiBase}/repos/${owner}/${repo}/git/ref/heads/${encodeURIComponent(baseBranch)}`,
        { headers }
      );
      if (!refRes.ok) {
        const txt = await refRes.text();
        return res
          .status(refRes.status)
          .json({ error: translateHttpError(refRes.status, platform, txt.slice(0, 140)) });
      }
      const refData = (await refRes.json()) as { object: { sha: string } };
      const baseSha = refData.object.sha;

      const createBranchRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/git/refs`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          ref: `refs/heads/${branchName}`,
          sha: baseSha,
        }),
      });
      if (!createBranchRes.ok) {
        const txt = await createBranchRes.text();
        return res.status(createBranchRes.status).json({
          error: translateHttpError(createBranchRes.status, platform, txt.slice(0, 140)),
        });
      }
      stepsLog.push({ key: 'branch', label: '同步主干并创建分支', detail: branchName });

      // Step 4: Write changed markdown files via Contents API
      for (const ch of changes) {
        const cleanPath = ch.path.replace(/^\/+/, '');
        const existingRes = await fetch(
          `${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}?ref=${encodeURIComponent(branchName)}`,
          { headers }
        );
        const existingSha = existingRes.ok
          ? ((await existingRes.json()) as { sha?: string }).sha
          : undefined;

        if (ch.action === 'deleted') {
          if (existingSha) {
            const delRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}`, {
              method: 'DELETE',
              headers,
              body: JSON.stringify({
                message: `corpus: remove ${cleanPath}`,
                sha: existingSha,
                branch: branchName,
              }),
            });
            if (!delRes.ok) {
              const txt = await delRes.text();
              return res.status(delRes.status).json({
                error: translateHttpError(delRes.status, platform, txt.slice(0, 140)),
              });
            }
          }
        } else {
          const putRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}`, {
            method: 'PUT',
            headers,
            body: JSON.stringify({
              message: `corpus: ${ch.action === 'added' ? 'add' : 'update'} ${cleanPath}`,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              branch: branchName,
              ...(existingSha ? { sha: existingSha } : {}),
            }),
          });
          if (!putRes.ok) {
            const txt = await putRes.text();
            return res.status(putRes.status).json({
              error: translateHttpError(putRes.status, platform, txt.slice(0, 140)),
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
      const headRef = forkOwner === owner ? branchName : `${forkOwner}:${branchName}`;
      const prRes = await fetch(`${apiBase}/repos/${owner}/${repo}/pulls`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          title: prTitle || `语料贡献：更新 ${changes.length} 张概念/推理卡片`,
          body: prBody || '',
          head: headRef,
          base: baseBranch,
        }),
      });
      if (!prRes.ok) {
        const txt = await prRes.text();
        return res
          .status(prRes.status)
          .json({ error: translateHttpError(prRes.status, platform, txt.slice(0, 160)) });
      }
      const prJson = (await prRes.json()) as { html_url: string; number: number };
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
      const createBranchRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/branches`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          access_token: token,
          refs: baseBranch,
          branch_name: branchName,
        }),
      });
      if (!createBranchRes.ok) {
        const txt = await createBranchRes.text();
        return res.status(createBranchRes.status).json({
          error: translateHttpError(createBranchRes.status, platform, txt.slice(0, 140)),
        });
      }
      stepsLog.push({ key: 'branch', label: '同步主干并创建分支', detail: branchName });

      for (const ch of changes) {
        const cleanPath = ch.path.replace(/^\/+/, '');
        const existingRes = await fetch(
          `${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}?ref=${encodeURIComponent(branchName)}&access_token=${encodeURIComponent(token)}`
        );
        const existingJson = existingRes.ok
          ? ((await existingRes.json()) as { sha?: string })
          : {};
        const existingSha = existingJson?.sha;

        if (ch.action === 'deleted') {
          if (existingSha) {
            await fetch(
              `${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}?access_token=${encodeURIComponent(token)}&sha=${encodeURIComponent(existingSha)}&message=${encodeURIComponent(`corpus: remove ${cleanPath}`)}&branch=${encodeURIComponent(branchName)}`,
              { method: 'DELETE' }
            );
          }
        } else if (existingSha) {
          const putRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}`, {
            method: 'PUT',
            headers,
            body: JSON.stringify({
              access_token: token,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              sha: existingSha,
              message: `corpus: update ${cleanPath}`,
              branch: branchName,
            }),
          });
          if (!putRes.ok) {
            const txt = await putRes.text();
            return res.status(putRes.status).json({
              error: translateHttpError(putRes.status, platform, txt.slice(0, 140)),
            });
          }
        } else {
          const postRes = await fetch(`${apiBase}/repos/${forkOwner}/${repo}/contents/${cleanPath}`, {
            method: 'POST',
            headers,
            body: JSON.stringify({
              access_token: token,
              content: Buffer.from(ch.afterContent, 'utf8').toString('base64'),
              message: `corpus: add ${cleanPath}`,
              branch: branchName,
            }),
          });
          if (!postRes.ok) {
            const txt = await postRes.text();
            return res.status(postRes.status).json({
              error: translateHttpError(postRes.status, platform, txt.slice(0, 140)),
            });
          }
        }
      }
      stepsLog.push({
        key: 'commit',
        label: '批量写入 Markdown 卡片',
        detail: `已提交 ${changes.length} 份语料文件变更`,
      });

      const headRef = forkOwner === owner ? branchName : `${forkOwner}:${branchName}`;
      const prRes = await fetch(`${apiBase}/repos/${owner}/${repo}/pulls`, {
        method: 'POST',
        headers,
        body: JSON.stringify({
          access_token: token,
          title: prTitle || `语料贡献：更新 ${changes.length} 张概念/推理卡片`,
          body: prBody || '',
          head: headRef,
          base: baseBranch,
        }),
      });
      if (!prRes.ok) {
        const txt = await prRes.text();
        return res
          .status(prRes.status)
          .json({ error: translateHttpError(prRes.status, platform, txt.slice(0, 160)) });
      }
      const prJson = (await prRes.json()) as { html_url: string; number: number };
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
    res.status(502).json({
      error: '提交贡献时网络连接异常，你的本地草稿已安全保存，请稍后重试。',
      detail: err instanceof Error ? err.message : String(err),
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

  try {
    const chat = ai.chats.create({
      model: selectedModel,
      history: formattedHistory,
      config: {
        systemInstruction,
      },
    });

    const stream = await chat.sendMessageStream({
      message: message.trim(),
    });

    for await (const chunk of stream) {
      const text = chunk.text;
      if (text) {
        res.write(`data: ${JSON.stringify({ delta: text })}\n\n`);
      }
    }

    res.write(`data: ${JSON.stringify({ done: true })}\n\n`);
    res.end();
  } catch (err) {
    const rawMsg = err instanceof Error ? err.message : String(err);
    let friendly = `模型响应异常：${rawMsg}`;
    if (rawMsg.includes('API_KEY_INVALID') || rawMsg.includes('PERMISSION_DENIED') || rawMsg.includes('403')) {
      friendly = 'Gemini API 密钥无效或权限不足，请在 Settings > Secrets 面板检查密钥配置。';
    } else if (rawMsg.includes('RESOURCE_EXHAUSTED') || rawMsg.includes('429')) {
      friendly = '请求频率超出配额限制，请稍候片刻再试，或切换至极速模式。';
    }
    res.write(`data: ${JSON.stringify({ error: friendly })}\n\n`);
    res.end();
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

startServer();
