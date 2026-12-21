import { isTauriRuntime } from '../bridge/tauriBridge';

export type FieldAssistType =
  | 'concept_definition'
  | 'concept_anchor'
  | 'concept_examples'
  | 'concept_dialogue_branch'
  | 'concept_dialogue_reply'
  | 'logic_premise'
  | 'logic_steps'
  | 'logic_conclusion';

const DEBUG_SERVER_KEY = 'worldtree_debug_server_url_v1';

export function getDebugServerUrl(): string {
  try {
    return localStorage.getItem(DEBUG_SERVER_KEY) || '';
  } catch {
    return '';
  }
}

export function setDebugServerUrl(url: string): void {
  try {
    const clean = url.trim().replace(/\/+$/, '');
    if (clean) {
      localStorage.setItem(DEBUG_SERVER_KEY, clean);
    } else {
      localStorage.removeItem(DEBUG_SERVER_KEY);
    }
  } catch {
    // Ignore storage quota errors
  }
}

export function resolveAiEndpoint(apiPath: string): string {
  const customBase = getDebugServerUrl();
  if (customBase) {
    return `${customBase}${apiPath}`;
  }
  if (isTauriRuntime()) {
    throw new Error(
      '当前处于本地离线沙盒模式（Tauri）。如需调用 AI 辅助，请在「追问助手」或本地调试设置中填写 Express 服务地址（例如 http://127.0.0.1:3000）。'
    );
  }
  return apiPath;
}

export async function requestFieldAssist<T>(
  field: FieldAssistType,
  payload: Record<string, unknown>,
  options?: { signal?: AbortSignal }
): Promise<T> {
  const endpoint = resolveAiEndpoint('/api/ai/assist-field');
  const res = await fetch(endpoint, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ field, payload }),
    signal: options?.signal,
  });

  const data = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) {
    throw new Error(data.error || `AI 辅助生成失败（状态码 ${res.status}）`);
  }
  return data;
}
