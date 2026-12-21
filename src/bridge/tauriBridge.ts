import { buildDagReport } from '../engine/dagEngine';
import { computeLineDiff, type DiffLine } from '../engine/diff';
import { buildExportDatasets } from '../engine/exporter';
import {
  parseConceptMarkdown,
  parseLogicMarkdown,
  serializeConceptMarkdown,
  serializeLogicMarkdown,
} from '../engine/parser';
import { getBundledSeedCorpus } from '../engine/seedData';
import type {
  ConceptCard,
  ContributionRecord,
  DagReport,
  DraftChange,
  ExportDatasetBundle,
  RepoConfig,
  SubmitPipelineStep,
  ValidationReport,
  LogicCard,
} from '../engine/types';
import { validateCorpus } from '../engine/validator';

interface TauriInternals {
  invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  transformCallback?: <T>(callback: (response: T) => void, once?: boolean) => number;
}

function getTauriInternals(): TauriInternals | null {
  if (typeof window === 'undefined') return null;
  const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals })
    .__TAURI_INTERNALS__;
  if (internals && typeof internals.invoke === 'function') {
    return internals;
  }
  return null;
}

export function isTauriRuntime(): boolean {
  return getTauriInternals() !== null;
}

async function invokeTauri<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const internals = getTauriInternals();
  if (!internals) {
    throw new Error('当前不在 Tauri 运行时环境中。');
  }
  return internals.invoke<T>(cmd, args);
}

export async function listenTauriEvent<T>(
  event: string,
  handler: (payload: T) => void
): Promise<() => void> {
  const internals = getTauriInternals();
  if (!internals || typeof internals.transformCallback !== 'function') {
    return () => {};
  }
  try {
    const callbackId = internals.transformCallback<{ payload: T }>((evt) => {
      handler(evt.payload);
    });
    const eventId = await internals.invoke<number>('plugin:event|listen', {
      event,
      target: { kind: 'Any' },
      handler: callbackId,
    });
    return () => {
      internals.invoke('plugin:event|unlisten', { event, eventId }).catch(() => {});
    };
  } catch {
    return () => {};
  }
}

export const DEFAULT_REPO_CONFIG: RepoConfig = {
  platform: 'github',
  owner: '',
  repo: '',
  baseBranch: 'main',
  conceptsDir: 'concepts',
  logicDir: 'logic',
  oauthClientId: '',
  oauthClientSecret: '',
  token: '',
  username: '',
  apiBaseUrl: '',
  oauthBaseUrl: '',
};

export interface WorkspaceStateResult {
  workspaceDir: string | null;
  defaultExportDir: string | null;
  concepts: ConceptCard[];
  logicCards: LogicCard[];
  baselineConcepts: Record<string, string>;
  baselineLogic: Record<string, string>;
  repoConfig: RepoConfig;
  contributions: ContributionRecord[];
  lastSyncedAt: string | null;
  dagReport: DagReport;
  validationReport: ValidationReport;
  draftChanges: DraftChange[];
}

export interface ImportedMarkdownPayload {
  kind: 'concept' | 'logic';
  filename: string;
  content: string;
}

export interface ImportCorpusResult {
  importedConcepts: number;
  importedLogic: number;
  state: WorkspaceStateResult;
}

export interface ExportDirResult {
  targetDir: string;
  conceptsCount: number;
  logicCount: number;
}

export interface ExportJsonlResult {
  outDir: string | null;
  bundle: ExportDatasetBundle;
}

export interface SyncUpstreamResult {
  updatedConcepts: number;
  updatedLogic: number;
  preservedDirtyIds: string[];
  removedCleanIds: string[];
  state: WorkspaceStateResult;
}

export interface DeviceCodeStartResult {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export type DeviceTokenPollResult =
  | { status: 'pending'; slowDown: boolean; suggestedIntervalSecs: number }
  | { status: 'authorized'; accessToken: string; username: string }
  | { status: 'failed'; error: string };

export const GITEE_NO_DEVICE_FLOW_NOTICE =
  'Gitee OpenAPI v5 暂不支持 RFC 8628 设备配对码（Device Flow）登录协议。请使用浏览器 OAuth 授权码登录，或在下方直接粘贴 Gitee 私人令牌（Private Token）。';

export function normalizeDagReport(raw: unknown): DagReport {
  const r = (raw || {}) as Partial<DagReport> & {
    cyclicNodeIds?: Iterable<string>;
    cyclicEdgeIds?: Iterable<string>;
  };
  return {
    nodes: r.nodes || {},
    edges: Array.isArray(r.edges) ? r.edges : [],
    cycles: Array.isArray(r.cycles) ? r.cycles : [],
    cyclicNodeIds:
      r.cyclicNodeIds instanceof Set
        ? r.cyclicNodeIds
        : new Set(Array.isArray(r.cyclicNodeIds) ? r.cyclicNodeIds : Array.from(r.cyclicNodeIds || [])),
    cyclicEdgeIds:
      r.cyclicEdgeIds instanceof Set
        ? r.cyclicEdgeIds
        : new Set(Array.isArray(r.cyclicEdgeIds) ? r.cyclicEdgeIds : Array.from(r.cyclicEdgeIds || [])),
    redLinks: Array.isArray(r.redLinks) ? r.redLinks : [],
    maxDepth: typeof r.maxDepth === 'number' ? r.maxDepth : 0,
    depthDistribution: r.depthDistribution || {},
    termToNodeId: r.termToNodeId || {},
  };
}

export function normalizeDiffLines(rawLines: unknown): DiffLine[] {
  if (!Array.isArray(rawLines)) return [];
  return rawLines.map((item) => {
    const line = (item || {}) as {
      type?: 'same' | 'added' | 'removed';
      kind?: 'same' | 'added' | 'removed';
      text?: string;
      oldLine?: number;
      newLine?: number;
    };
    return {
      type: line.type || line.kind || 'same',
      text: line.text || '',
      oldLine: line.oldLine,
      newLine: line.newLine,
    };
  });
}

export function normalizeRepoConfig(raw?: Partial<RepoConfig> | null): RepoConfig {
  return {
    ...DEFAULT_REPO_CONFIG,
    ...(raw || {}),
    oauthClientSecret: raw?.oauthClientSecret || '',
    apiBaseUrl: raw?.apiBaseUrl || '',
    oauthBaseUrl: raw?.oauthBaseUrl || '',
  };
}

function toRustRepoConfig(cfg: RepoConfig): Record<string, unknown> {
  return {
    platform: cfg.platform || 'github',
    owner: cfg.owner || '',
    repo: cfg.repo || '',
    baseBranch: cfg.baseBranch || 'main',
    conceptsDir: cfg.conceptsDir || 'concepts',
    logicDir: cfg.logicDir || 'logic',
    oauthClientId: cfg.oauthClientId || '',
    oauthClientSecret: cfg.oauthClientSecret || '',
    token: cfg.token || '',
    username: cfg.username || '',
    ...(cfg.apiBaseUrl?.trim() ? { apiBaseUrl: cfg.apiBaseUrl.trim() } : {}),
    ...(cfg.oauthBaseUrl?.trim() ? { oauthBaseUrl: cfg.oauthBaseUrl.trim() } : {}),
  };
}

function normalizeWorkspacePayload(raw: unknown): WorkspaceStateResult {
  const p = (raw || {}) as {
    workspaceDir?: string | null;
    defaultExportDir?: string | null;
    concepts?: ConceptCard[];
    logicCards?: LogicCard[];
    baselineConcepts?: Record<string, string>;
    baselineLogic?: Record<string, string>;
    repoConfig?: RepoConfig;
    contributions?: ContributionRecord[];
    lastSyncedAt?: string | null;
    dagReport?: unknown;
    validationReport?: ValidationReport;
    draftChanges?: DraftChange[];
  };
  const concepts = Array.isArray(p.concepts) ? p.concepts : [];
  const logicCards = Array.isArray(p.logicCards) ? p.logicCards : [];
  const dagReport = p.dagReport
    ? normalizeDagReport(p.dagReport)
    : buildDagReport(concepts, logicCards);
  const validationReport =
    p.validationReport || validateCorpus(concepts, logicCards, dagReport);

  return {
    workspaceDir: p.workspaceDir ?? null,
    defaultExportDir: p.defaultExportDir ?? null,
    concepts,
    logicCards,
    baselineConcepts: p.baselineConcepts || {},
    baselineLogic: p.baselineLogic || {},
    repoConfig: normalizeRepoConfig(p.repoConfig),
    contributions: Array.isArray(p.contributions) ? p.contributions : [],
    lastSyncedAt: p.lastSyncedAt ?? null,
    dagReport,
    validationReport,
    draftChanges: Array.isArray(p.draftChanges) ? p.draftChanges : [],
  };
}

export async function loadWorkspaceFromTauriOrServerSeed(
  signal?: AbortSignal
): Promise<WorkspaceStateResult | null> {
  if (signal?.aborted) return null;
  if (isTauriRuntime()) {
    const raw = await invokeTauri<unknown>('load_workspace_state');
    if (signal?.aborted) return null;
    if (!raw || typeof raw !== 'object' || !('concepts' in raw)) {
      return null;
    }
    return normalizeWorkspacePayload(raw);
  }
  try {
    const res = await fetch('/api/corpus/seed', signal ? { signal } : undefined);
    if (signal?.aborted || !res.ok) return null;
    const data = (await res.json()) as {
      concepts?: Array<{ id: string; content: string }>;
      logic?: Array<{ id: string; content: string }>;
    };
    if (!Array.isArray(data.concepts) || data.concepts.length === 0) return null;
    const concepts = data.concepts.map((f) => parseConceptMarkdown(f.content, f.id));
    const logicCards = (data.logic || []).map((f) => parseLogicMarkdown(f.content, f.id));
    const baselineConcepts: Record<string, string> = {};
    for (const c of concepts) baselineConcepts[c.id] = serializeConceptMarkdown(c);
    const baselineLogic: Record<string, string> = {};
    for (const l of logicCards) baselineLogic[l.id] = serializeLogicMarkdown(l);
    const dagReport = buildDagReport(concepts, logicCards);
    const validationReport = validateCorpus(concepts, logicCards, dagReport);
    return {
      workspaceDir: null,
      defaultExportDir: null,
      concepts,
      logicCards,
      baselineConcepts,
      baselineLogic,
      repoConfig: { ...DEFAULT_REPO_CONFIG },
      contributions: [],
      lastSyncedAt: null,
      dagReport,
      validationReport,
      draftChanges: [],
    };
  } catch {
    return null;
  }
}

export async function setTauriWorkspaceDir(dir: string): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('set_workspace_dir', { dir });
  return normalizeWorkspacePayload(raw);
}

export async function saveConceptInTauri(
  originalId: string | null,
  card: ConceptCard
): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('save_concept_card', {
    originalId,
    card,
  });
  return normalizeWorkspacePayload(raw);
}

export async function saveLogicInTauri(
  originalId: string | null,
  card: LogicCard
): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('save_logic_card', {
    originalId,
    card,
  });
  return normalizeWorkspacePayload(raw);
}

export async function deleteConceptInTauri(id: string): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('delete_concept_card', { id });
  return normalizeWorkspacePayload(raw);
}

export async function deleteLogicInTauri(id: string): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('delete_logic_card', { id });
  return normalizeWorkspacePayload(raw);
}

export async function claimRedLinkInTauri(
  term: string
): Promise<{ card: ConceptCard; state: WorkspaceStateResult }> {
  const raw = await invokeTauri<{ card: ConceptCard; state: unknown }>('claim_redlink', { term });
  return {
    card: raw.card,
    state: normalizeWorkspacePayload(raw.state),
  };
}

export async function diffCardDraftViaBridge(
  cardType: 'concept' | 'logic',
  id: string,
  beforeText: string,
  afterText: string
): Promise<DiffLine[]> {
  if (isTauriRuntime()) {
    const raw = await invokeTauri<unknown>('diff_card_draft', { cardType, id });
    return normalizeDiffLines(raw);
  }
  return computeLineDiff(beforeText, afterText);
}

export async function revertDraftInTauri(
  cardType: 'concept' | 'logic',
  id: string
): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('revert_draft', { cardType, id });
  return normalizeWorkspacePayload(raw);
}

export async function revertAllDraftsInTauri(): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('revert_all_drafts');
  return normalizeWorkspacePayload(raw);
}

export async function resetToSeedInTauri(): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('reset_to_seed');
  return normalizeWorkspacePayload(raw);
}

export async function saveRepoConfigInTauri(config: RepoConfig): Promise<WorkspaceStateResult> {
  const raw = await invokeTauri<unknown>('save_repo_config', {
    config: toRustRepoConfig(config),
  });
  return normalizeWorkspacePayload(raw);
}

export async function importCorpusDirInTauri(sourceDir: string): Promise<ImportCorpusResult> {
  const raw = await invokeTauri<{
    importedConcepts: number;
    importedLogic: number;
    state: unknown;
  }>('import_corpus_dir', { sourceDir });
  return {
    importedConcepts: raw.importedConcepts,
    importedLogic: raw.importedLogic,
    state: normalizeWorkspacePayload(raw.state),
  };
}

export async function importMarkdownFilesInTauri(
  files: ImportedMarkdownPayload[]
): Promise<ImportCorpusResult> {
  const raw = await invokeTauri<{
    importedConcepts: number;
    importedLogic: number;
    state: unknown;
  }>('import_markdown_files', { files });
  return {
    importedConcepts: raw.importedConcepts,
    importedLogic: raw.importedLogic,
    state: normalizeWorkspacePayload(raw.state),
  };
}

export async function exportCorpusDirInTauri(targetDir?: string): Promise<ExportDirResult> {
  return invokeTauri<ExportDirResult>('export_corpus_dir', {
    targetDir: targetDir || null,
  });
}

export async function exportJsonlBundleViaBridge(
  concepts: ConceptCard[],
  logicCards: LogicCard[],
  dagReport: DagReport,
  validationReport: ValidationReport,
  outDir?: string
): Promise<ExportJsonlResult> {
  if (isTauriRuntime()) {
    return invokeTauri<ExportJsonlResult>('export_jsonl_bundle', {
      outDir: outDir || null,
      writeToDisk: true,
    });
  }
  const bundle = buildExportDatasets(concepts, logicCards, dagReport, validationReport);
  return { outDir: null, bundle };
}

export async function syncUpstreamViaBridge(
  config: RepoConfig,
  overwriteDirty = false
): Promise<
  | { mode: 'tauri'; result: SyncUpstreamResult }
  | {
      mode: 'browser';
      concepts: Array<{ id: string; content: string }>;
      logic: Array<{ id: string; content: string }>;
    }
> {
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    const raw = await invokeTauri<{
      outcome: {
        updatedConcepts: number;
        updatedLogic: number;
        preservedDirtyIds: string[];
        removedCleanIds: string[];
      };
      state: unknown;
    }>('sync_upstream_corpus', { overwriteDirty });
    return {
      mode: 'tauri',
      result: {
        updatedConcepts: raw.outcome.updatedConcepts,
        updatedLogic: raw.outcome.updatedLogic,
        preservedDirtyIds: raw.outcome.preservedDirtyIds || [],
        removedCleanIds: raw.outcome.removedCleanIds || [],
        state: normalizeWorkspacePayload(raw.state),
      },
    };
  }

  const res = await fetch('/api/git/sync', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      platform: config.platform,
      owner: config.owner.trim(),
      repo: config.repo.trim(),
      baseBranch: config.baseBranch.trim() || 'main',
      conceptsDir: config.conceptsDir.trim() || 'concepts',
      logicDir: config.logicDir.trim() || 'logic',
      token: config.token.trim(),
      ...(config.apiBaseUrl?.trim() ? { apiBaseUrl: config.apiBaseUrl.trim() } : {}),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    concepts?: Array<{ id: string; content: string }>;
    logic?: Array<{ id: string; content: string }>;
    error?: string;
  };
  if (!res.ok) {
    throw new Error(data.error || '同步远端快照失败。');
  }
  return {
    mode: 'browser',
    concepts: data.concepts || [],
    logic: data.logic || [],
  };
}

export async function startGithubDeviceFlowViaBridge(
  config: RepoConfig
): Promise<DeviceCodeStartResult> {
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    return invokeTauri<DeviceCodeStartResult>('github_device_code_start', {
      clientId: config.oauthClientId.trim() || null,
    });
  }

  const res = await fetch('/api/github/device-code', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      clientId: config.oauthClientId.trim(),
      ...(config.oauthBaseUrl?.trim() ? { oauthBaseUrl: config.oauthBaseUrl.trim() } : {}),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    device_code?: string;
    user_code?: string;
    verification_uri?: string;
    expires_in?: number;
    interval?: number;
    error?: string;
  };
  if (!res.ok || !data.user_code || !data.device_code) {
    throw new Error(data.error || '无法发起设备码授权，请核对 Client ID。');
  }
  return {
    deviceCode: data.device_code,
    userCode: data.user_code,
    verificationUri: data.verification_uri || 'https://github.com/login/device',
    expiresIn: data.expires_in || 900,
    interval: data.interval || 5,
  };
}

export async function pollGithubDeviceTokenViaBridge(
  config: RepoConfig,
  deviceCode: string
): Promise<DeviceTokenPollResult> {
  if (isTauriRuntime()) {
    const raw = await invokeTauri<{
      status: 'pending' | 'authorized';
      slow_down?: boolean;
      suggested_interval_secs?: number;
      access_token?: string;
      username?: string;
    }>('github_device_code_poll', {
      deviceCode,
      clientId: config.oauthClientId.trim() || null,
    });
    if (raw.status === 'authorized' && raw.access_token) {
      return {
        status: 'authorized',
        accessToken: raw.access_token,
        username: raw.username || '',
      };
    }
    return {
      status: 'pending',
      slowDown: Boolean(raw.slow_down),
      suggestedIntervalSecs: raw.suggested_interval_secs || 5,
    };
  }

  const res = await fetch('/api/github/device-token', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      clientId: config.oauthClientId.trim(),
      deviceCode,
      ...(config.apiBaseUrl?.trim() ? { apiBaseUrl: config.apiBaseUrl.trim() } : {}),
      ...(config.oauthBaseUrl?.trim() ? { oauthBaseUrl: config.oauthBaseUrl.trim() } : {}),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    status?: string;
    accessToken?: string;
    username?: string;
    error?: string;
  };
  if (data.status === 'authorized' && data.accessToken) {
    return {
      status: 'authorized',
      accessToken: data.accessToken,
      username: data.username || '',
    };
  }
  if (data.status === 'pending') {
    return {
      status: 'pending',
      slowDown: data.error === 'slow_down',
      suggestedIntervalSecs: data.error === 'slow_down' ? 10 : 5,
    };
  }
  return {
    status: 'failed',
    error: data.error || '授权未完成，请重试。',
  };
}

export async function getGiteeOAuthAuthorizeUrlViaBridge(
  config: RepoConfig,
  redirectUri: string,
  state = 'worldtree'
): Promise<string> {
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    return invokeTauri<string>('gitee_oauth_authorize_url', {
      redirectUri,
      stateParam: state,
    });
  }
  const res = await fetch('/api/gitee/oauth-url', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      clientId: config.oauthClientId.trim(),
      redirectUri,
      state,
      ...(config.oauthBaseUrl?.trim() ? { oauthBaseUrl: config.oauthBaseUrl.trim() } : {}),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as { url?: string; error?: string };
  if (!res.ok || !data.url) {
    throw new Error(data.error || '生成 Gitee 授权链接失败。');
  }
  return data.url;
}

export async function exchangeGiteeOAuthCodeViaBridge(
  config: RepoConfig,
  code: string,
  redirectUri: string
): Promise<{ accessToken: string; username: string }> {
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    return invokeTauri<{ accessToken: string; username: string }>(
      'exchange_gitee_oauth_code',
      { code, redirectUri }
    );
  }
  const res = await fetch('/api/gitee/oauth-exchange', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      clientId: config.oauthClientId.trim(),
      clientSecret: (config.oauthClientSecret || '').trim(),
      code: code.trim(),
      redirectUri: redirectUri.trim(),
      ...(config.apiBaseUrl?.trim() ? { apiBaseUrl: config.apiBaseUrl.trim() } : {}),
      ...(config.oauthBaseUrl?.trim() ? { oauthBaseUrl: config.oauthBaseUrl.trim() } : {}),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    accessToken?: string;
    username?: string;
    error?: string;
  };
  if (!res.ok || !data.accessToken) {
    throw new Error(data.error || 'Gitee 授权码换取令牌失败。');
  }
  return { accessToken: data.accessToken, username: data.username || '' };
}

export async function submitPrViaBridge(params: {
  config: RepoConfig;
  prTitle: string;
  prBody: string;
  changes: DraftChange[];
  onProgress?: (steps: SubmitPipelineStep[]) => void;
}): Promise<
  | { mode: 'tauri'; record: ContributionRecord; state: WorkspaceStateResult }
  | {
      mode: 'browser';
      record: ContributionRecord;
      username: string;
      steps: SubmitPipelineStep[];
    }
> {
  const { config, prTitle, prBody, changes, onProgress } = params;
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    const unlisten = onProgress
      ? await listenTauriEvent<SubmitPipelineStep[]>('submit-progress', onProgress)
      : () => {};
    try {
      const raw = await invokeTauri<{
        record: ContributionRecord;
        state: unknown;
      }>('submit_pr', {
        tokenOverride: config.token.trim() || null,
      });
      return {
        mode: 'tauri',
        record: raw.record,
        state: normalizeWorkspacePayload(raw.state),
      };
    } finally {
      unlisten();
    }
  }

  const res = await fetch('/api/git/submit-pr', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      platform: config.platform,
      owner: config.owner.trim(),
      repo: config.repo.trim(),
      baseBranch: config.baseBranch.trim() || 'main',
      token: config.token.trim(),
      prTitle,
      prBody,
      branchSlug: changes[0]?.cardId || 'corpus',
      ...(config.apiBaseUrl?.trim() ? { apiBaseUrl: config.apiBaseUrl.trim() } : {}),
      changes: changes.map((d) => ({
        path: d.path,
        action: d.action,
        afterContent: d.afterContent,
      })),
    }),
  });
  const data = (await res.json().catch(() => ({}))) as {
    success?: boolean;
    username?: string;
    branchName?: string;
    prUrl?: string;
    prNumber?: number;
    steps?: Array<{ key: string; label: string; detail: string }>;
    error?: string;
  };
  if (!res.ok || !data.success) {
    throw new Error(data.error || '自动化提交流水线执行失败，本地草稿未丢失。');
  }
  const steps: SubmitPipelineStep[] = (data.steps || []).map((s) => ({
    key: s.key,
    label: s.label,
    detail: s.detail,
    status: 'done',
  }));
  const record: ContributionRecord = {
    id: `contrib_${Date.now()}`,
    timestamp: new Date().toISOString(),
    platform: config.platform,
    repoFullName: `${config.owner}/${config.repo}`,
    branchName: data.branchName || '',
    prUrl: data.prUrl || '',
    prNumber: data.prNumber,
    title: prTitle,
    changedCount: changes.length,
    status: 'submitted',
  };
  return {
    mode: 'browser',
    record,
    username: data.username || '',
    steps,
  };
}

export async function refreshContributionStatusesViaBridge(
  config: RepoConfig,
  contributions: ContributionRecord[]
): Promise<
  | { mode: 'tauri'; state: WorkspaceStateResult }
  | { mode: 'browser'; updated: ContributionRecord[] }
> {
  if (isTauriRuntime()) {
    await saveRepoConfigInTauri(config);
    const raw = await invokeTauri<unknown>('refresh_contribution_statuses');
    return { mode: 'tauri', state: normalizeWorkspacePayload(raw) };
  }

  const updated = await Promise.all(
    contributions.map(async (item) => {
      if (!item.prNumber) return item;
      const [ownerPart, repoPart] = item.repoFullName.split('/');
      const owner = ownerPart || config.owner;
      const repo = repoPart || config.repo;
      if (!owner || !repo) return item;
      try {
        const res = await fetch('/api/git/pr-status', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            platform: item.platform,
            owner,
            repo,
            prNumber: item.prNumber,
            token: config.token.trim(),
            ...(config.apiBaseUrl?.trim() ? { apiBaseUrl: config.apiBaseUrl.trim() } : {}),
          }),
        });
        if (!res.ok) return item;
        const data = (await res.json()) as {
          status?: 'open' | 'merged' | 'closed';
          prUrl?: string;
        };
        return {
          ...item,
          status: data.status || item.status,
          prUrl: data.prUrl || item.prUrl,
        };
      } catch {
        return item;
      }
    })
  );

  return { mode: 'browser', updated };
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!url) return;
  if (isTauriRuntime()) {
    try {
      await invokeTauri('plugin:opener|open_url', { url });
      return;
    } catch {
      // Fallback to window.open
    }
  }
  window.open(url, '_blank', 'noopener,noreferrer');
}

export async function pickDirectoryInTauri(title: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  try {
    const selected = await invokeTauri<string | string[] | null>('plugin:dialog|open', {
      options: {
        directory: true,
        multiple: false,
        title,
      },
    });
    if (typeof selected === 'string') return selected;
    if (Array.isArray(selected) && selected.length > 0) return selected[0];
    return null;
  } catch {
    return null;
  }
}

export function getSeedCorpusFallback() {
  return getBundledSeedCorpus();
}
