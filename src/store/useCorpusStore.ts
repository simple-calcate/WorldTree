import { create } from 'zustand';
import {
  claimRedLinkInTauri,
  DEFAULT_REPO_CONFIG,
  deleteConceptInTauri,
  deleteLogicInTauri,
  exportCorpusDirInTauri,
  exportJsonlBundleViaBridge,
  importCorpusDirInTauri,
  importMarkdownFilesInTauri,
  isTauriRuntime,
  loadWorkspaceFromTauriOrServerSeed,
  normalizeRepoConfig,
  refreshContributionStatusesViaBridge,
  resetToSeedInTauri,
  revertAllDraftsInTauri,
  revertDraftInTauri,
  saveConceptInTauri,
  saveLogicInTauri,
  saveRepoConfigInTauri,
  setTauriWorkspaceDir,
  type ExportDirResult,
  type ExportJsonlResult,
  type ImportedMarkdownPayload,
  type WorkspaceStateResult,
} from '../bridge/tauriBridge';
import { buildDagReport, isRedLinkNodeId } from '../engine/dagEngine';
import {
  parseConceptMarkdown,
  parseLogicMarkdown,
  serializeConceptMarkdown,
  serializeLogicMarkdown,
  slugifyTerm,
} from '../engine/parser';
import { getBundledSeedCorpus } from '../engine/seedData';
import type {
  ConceptCard,
  ContributionRecord,
  DagReport,
  DraftChange,
  LogicCard,
  RepoConfig,
  ValidationReport,
} from '../engine/types';
import { validateCorpus } from '../engine/validator';

export type WorkspaceTab = 'graph' | 'redlinks' | 'logic' | 'chat' | 'export';
export type GraphViewMode = 'subtree' | 'global';
export type GraphDirection = 'BT' | 'TB';
export type ChatRoleId =
  | 'boundary_probe'
  | 'recursive_unpacking'
  | 'disambiguation'
  | 'de_labeling'
  | 'logic_review';
export type ChatModelId = 'gemini-4-hydrogen' | 'gemini-3.1-flash-lite';

export interface ChatThreadMessage {
  id: string;
  role: 'user' | 'assistant';
  text: string;
}

const STORAGE_KEY_STATE = 'concept_dag_studio_local_state_v1';

interface PersistedLocalData {
  baselineConcepts: Record<string, string>;
  baselineLogic: Record<string, string>;
  concepts: ConceptCard[];
  logicCards: LogicCard[];
  repoConfig: RepoConfig;
  contributions: ContributionRecord[];
  lastSyncedAt?: string | null;
}

function computeBaselineMap(concepts: ConceptCard[], logicCards: LogicCard[]) {
  const baselineConcepts: Record<string, string> = {};
  for (const c of concepts) {
    baselineConcepts[c.id] = serializeConceptMarkdown(c);
  }
  const baselineLogic: Record<string, string> = {};
  for (const l of logicCards) {
    baselineLogic[l.id] = serializeLogicMarkdown(l);
  }
  return { baselineConcepts, baselineLogic };
}

function hasSavedBrowserState(): boolean {
  try {
    const raw = localStorage.getItem(STORAGE_KEY_STATE);
    if (!raw) return false;
    const parsed = JSON.parse(raw) as Partial<PersistedLocalData>;
    return Array.isArray(parsed.concepts) && parsed.concepts.length > 0;
  } catch {
    return false;
  }
}

function loadInitialData(): PersistedLocalData {
  try {
    const raw = localStorage.getItem(STORAGE_KEY_STATE);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<PersistedLocalData>;
      if (Array.isArray(parsed.concepts) && parsed.concepts.length > 0) {
        const concepts = parsed.concepts;
        const logicCards = Array.isArray(parsed.logicCards) ? parsed.logicCards : [];
        const fallbackBase = computeBaselineMap(concepts, logicCards);
        return {
          concepts,
          logicCards,
          baselineConcepts: parsed.baselineConcepts || fallbackBase.baselineConcepts,
          baselineLogic: parsed.baselineLogic || fallbackBase.baselineLogic,
          repoConfig: normalizeRepoConfig(parsed.repoConfig),
          contributions: Array.isArray(parsed.contributions) ? parsed.contributions : [],
          lastSyncedAt: parsed.lastSyncedAt ?? null,
        };
      }
    }
  } catch {
    // Fallback to bundled seed corpus
  }

  const seed = getBundledSeedCorpus();
  const base = computeBaselineMap(seed.concepts, seed.logicCards);
  return {
    concepts: seed.concepts,
    logicCards: seed.logicCards,
    baselineConcepts: base.baselineConcepts,
    baselineLogic: base.baselineLogic,
    repoConfig: { ...DEFAULT_REPO_CONFIG },
    contributions: [],
    lastSyncedAt: null,
  };
}

function persistLocalData(data: PersistedLocalData) {
  if (isTauriRuntime()) return;
  try {
    localStorage.setItem(STORAGE_KEY_STATE, JSON.stringify(data));
  } catch {
    // Ignore storage quota errors gracefully
  }
}

export function computeDraftChanges(
  concepts: ConceptCard[],
  logicCards: LogicCard[],
  baselineConcepts: Record<string, string>,
  baselineLogic: Record<string, string>,
  conceptsDir: string,
  logicDir: string
): DraftChange[] {
  const changes: DraftChange[] = [];
  const cleanConceptDir = (conceptsDir || 'concepts').replace(/^\/+|\/+$/g, '');
  const cleanLogicDir = (logicDir || 'logic').replace(/^\/+|\/+$/g, '');

  const currentConceptIds = new Set<string>();
  for (const c of concepts) {
    currentConceptIds.add(c.id);
    const afterMd = serializeConceptMarkdown(c);
    const beforeMd = baselineConcepts[c.id];
    if (beforeMd === undefined) {
      changes.push({
        path: `${cleanConceptDir}/${c.id}.md`,
        cardType: 'concept',
        cardId: c.id,
        title: c.title,
        action: 'added',
        beforeContent: '',
        afterContent: afterMd,
      });
    } else if (beforeMd.trim() !== afterMd.trim()) {
      changes.push({
        path: `${cleanConceptDir}/${c.id}.md`,
        cardType: 'concept',
        cardId: c.id,
        title: c.title,
        action: 'modified',
        beforeContent: beforeMd,
        afterContent: afterMd,
      });
    }
  }
  for (const [id, beforeMd] of Object.entries(baselineConcepts)) {
    if (!currentConceptIds.has(id)) {
      const parsed = parseConceptMarkdown(beforeMd, id);
      changes.push({
        path: `${cleanConceptDir}/${id}.md`,
        cardType: 'concept',
        cardId: id,
        title: parsed.title,
        action: 'deleted',
        beforeContent: beforeMd,
        afterContent: '',
      });
    }
  }

  const currentLogicIds = new Set<string>();
  for (const l of logicCards) {
    currentLogicIds.add(l.id);
    const afterMd = serializeLogicMarkdown(l);
    const beforeMd = baselineLogic[l.id];
    if (beforeMd === undefined) {
      changes.push({
        path: `${cleanLogicDir}/${l.id}.md`,
        cardType: 'logic',
        cardId: l.id,
        title: l.title,
        action: 'added',
        beforeContent: '',
        afterContent: afterMd,
      });
    } else if (beforeMd.trim() !== afterMd.trim()) {
      changes.push({
        path: `${cleanLogicDir}/${l.id}.md`,
        cardType: 'logic',
        cardId: l.id,
        title: l.title,
        action: 'modified',
        beforeContent: beforeMd,
        afterContent: afterMd,
      });
    }
  }
  for (const [id, beforeMd] of Object.entries(baselineLogic)) {
    if (!currentLogicIds.has(id)) {
      const parsed = parseLogicMarkdown(beforeMd, id);
      changes.push({
        path: `${cleanLogicDir}/${id}.md`,
        cardType: 'logic',
        cardId: id,
        title: parsed.title,
        action: 'deleted',
        beforeContent: beforeMd,
        afterContent: '',
      });
    }
  }

  return changes;
}

function formatBridgeError(err: unknown, fallback: string): string {
  if (typeof err === 'string' && err.trim()) return err.trim();
  if (err instanceof Error && err.message.trim()) return err.message.trim();
  return fallback;
}

interface CorpusStoreState {
  hydrated: boolean;
  sandboxRootPath: string | null;
  defaultExportDir: string | null;
  lastSyncedAt: string | null;
  externalSyncSeq: number;
  lastBridgeError: string | null;

  activeTab: WorkspaceTab;
  graphViewMode: GraphViewMode;
  graphDirection: GraphDirection;
  subtreeHops: number;
  selectedNodeId: string | null;
  selectedLogicId: string | null;
  submitModalOpen: boolean;
  mobileSheetOpen: boolean;

  concepts: ConceptCard[];
  logicCards: LogicCard[];
  baselineConcepts: Record<string, string>;
  baselineLogic: Record<string, string>;
  repoConfig: RepoConfig;
  contributions: ContributionRecord[];

  dagReport: DagReport;
  validationReport: ValidationReport;
  draftChanges: DraftChange[];

  hydrateWorkspace: (signal?: AbortSignal) => Promise<void>;
  applyTauriWorkspaceState: (
    res: WorkspaceStateResult,
    options?: { isEcho?: boolean; preserveError?: boolean }
  ) => void;
  clearBridgeError: () => void;
  setWorkspaceDir: (dir: string) => Promise<void>;

  setActiveTab: (tab: WorkspaceTab) => void;
  setGraphViewMode: (mode: GraphViewMode) => void;
  setGraphDirection: (dir: GraphDirection) => void;
  setSubtreeHops: (hops: number) => void;
  selectNode: (nodeId: string | null, openSheet?: boolean) => void;
  selectLogicCard: (logicId: string | null) => void;
  setSubmitModalOpen: (open: boolean) => void;
  setMobileSheetOpen: (open: boolean) => void;

  updateConcept: (originalId: string, updated: ConceptCard) => void;
  createConcept: (title?: string) => ConceptCard;
  claimRedLink: (term: string) => ConceptCard;
  deleteConcept: (id: string) => void;
  revertConceptDraft: (id: string) => void;

  updateLogicCard: (originalId: string, updated: LogicCard) => void;
  createLogicCard: () => LogicCard;
  deleteLogicCard: (id: string) => void;
  revertLogicDraft: (id: string) => void;
  revertAllDrafts: () => void;

  importCorpusDir: (sourceDir: string) => Promise<{ concepts: number; logic: number }>;
  importMarkdownFiles: (
    files: ImportedMarkdownPayload[]
  ) => Promise<{ concepts: number; logic: number }>;
  exportCorpusDir: (targetDir?: string) => Promise<ExportDirResult | null>;
  exportJsonlBundle: (outDir?: string) => Promise<ExportJsonlResult>;

  chatMessages: ChatThreadMessage[];
  chatRoleId: ChatRoleId;
  chatModel: ChatModelId;
  chatConceptId: string;

  setChatRoleId: (roleId: ChatRoleId) => void;
  setChatModel: (model: ChatModelId) => void;
  setChatConceptId: (conceptId: string) => void;
  appendChatMessage: (msg: ChatThreadMessage) => void;
  updateLastAssistantMessage: (text: string) => void;
  clearChatMessages: () => void;

  updateRepoConfig: (patch: Partial<RepoConfig>) => void;
  applySyncedSnapshot: (
    conceptFiles: Array<{ id: string; content: string }>,
    logicFiles: Array<{ id: string; content: string }>,
    overwriteDirty?: boolean
  ) => { preservedDirtyIds: string[] };
  markDraftsCommitted: (record: ContributionRecord, committedChanges?: DraftChange[]) => void;
  applyContributionStatuses: (updated: ContributionRecord[]) => void;
  refreshContributionStatuses: () => Promise<void>;
  resetToSeedCorpus: () => void;
}

let mutationRevision = 0;
let activeHydrateAbortController: AbortController | null = null;
let hydrateRunSeq = 0;

function bumpMutationRevision(): number {
  activeHydrateAbortController?.abort();
  activeHydrateAbortController = null;
  return ++mutationRevision;
}

const initial = loadInitialData();
const initialDag = buildDagReport(initial.concepts, initial.logicCards);
const initialValidation = validateCorpus(initial.concepts, initial.logicCards, initialDag);
const initialDrafts = computeDraftChanges(
  initial.concepts,
  initial.logicCards,
  initial.baselineConcepts,
  initial.baselineLogic,
  initial.repoConfig.conceptsDir,
  initial.repoConfig.logicDir
);

function recomputeAndPersist(
  concepts: ConceptCard[],
  logicCards: LogicCard[],
  baselineConcepts: Record<string, string>,
  baselineLogic: Record<string, string>,
  repoConfig: RepoConfig,
  contributions: ContributionRecord[],
  lastSyncedAt: string | null = null
) {
  const dagReport = buildDagReport(concepts, logicCards);
  const validationReport = validateCorpus(concepts, logicCards, dagReport);
  const draftChanges = computeDraftChanges(
    concepts,
    logicCards,
    baselineConcepts,
    baselineLogic,
    repoConfig.conceptsDir,
    repoConfig.logicDir
  );
  persistLocalData({
    concepts,
    logicCards,
    baselineConcepts,
    baselineLogic,
    repoConfig,
    contributions,
    lastSyncedAt,
  });
  return { dagReport, validationReport, draftChanges };
}

export const useCorpusStore = create<CorpusStoreState>((set, get) => {
  const captureRollbackSnapshot = () => {
    const s = get();
    return {
      concepts: s.concepts,
      logicCards: s.logicCards,
      baselineConcepts: s.baselineConcepts,
      baselineLogic: s.baselineLogic,
      repoConfig: s.repoConfig,
      contributions: s.contributions,
      lastSyncedAt: s.lastSyncedAt,
      selectedNodeId: s.selectedNodeId,
      selectedLogicId: s.selectedLogicId,
      dagReport: s.dagReport,
      validationReport: s.validationReport,
      draftChanges: s.draftChanges,
    };
  };

  const rollbackTauriMutation = (
    rev: number,
    prev: ReturnType<typeof captureRollbackSnapshot>,
    err: unknown,
    fallbackMsg: string
  ) => {
    const message = formatBridgeError(err, fallbackMsg);
    if (mutationRevision !== rev) {
      set({ lastBridgeError: message });
      return;
    }
    set((curr) => ({
      ...prev,
      externalSyncSeq: curr.externalSyncSeq + 1,
      lastBridgeError: message,
    }));
    loadWorkspaceFromTauriOrServerSeed()
      .then((canonical) => {
        if (canonical && mutationRevision === rev) {
          get().applyTauriWorkspaceState(canonical, { preserveError: true });
        }
      })
      .catch(() => {});
  };

  return {
  hydrated: false,
  sandboxRootPath: null,
  defaultExportDir: null,
  lastSyncedAt: initial.lastSyncedAt ?? null,
  externalSyncSeq: 0,
  lastBridgeError: null,

  activeTab: 'graph',
  graphViewMode: 'subtree',
  graphDirection: 'BT',
  subtreeHops: 2,
  selectedNodeId: initial.concepts[0]?.id || null,
  selectedLogicId: initial.logicCards[0]?.id || null,
  submitModalOpen: false,
  mobileSheetOpen: false,

  concepts: initial.concepts,
  logicCards: initial.logicCards,
  baselineConcepts: initial.baselineConcepts,
  baselineLogic: initial.baselineLogic,
  repoConfig: initial.repoConfig,
  contributions: initial.contributions,

  dagReport: initialDag,
  validationReport: initialValidation,
  draftChanges: initialDrafts,

  chatMessages: [],
  chatRoleId: 'boundary_probe',
  chatModel: 'gemini-4-hydrogen',
  chatConceptId: initial.concepts[0]?.id || '',

  clearBridgeError: () => set({ lastBridgeError: null }),

  applyTauriWorkspaceState: (res, options) => {
    const state = get();
    const keepSelectedNode =
      state.selectedNodeId &&
      (isRedLinkNodeId(state.selectedNodeId) ||
        res.concepts.some((c) => c.id === state.selectedNodeId))
        ? state.selectedNodeId
        : res.concepts[0]?.id || null;
    const keepSelectedLogic =
      state.selectedLogicId && res.logicCards.some((l) => l.id === state.selectedLogicId)
        ? state.selectedLogicId
        : res.logicCards[0]?.id || null;
    const keepChatConcept =
      state.chatConceptId && res.concepts.some((c) => c.id === state.chatConceptId)
        ? state.chatConceptId
        : res.concepts[0]?.id || '';

    set({
      hydrated: true,
      sandboxRootPath: res.workspaceDir,
      defaultExportDir: res.defaultExportDir,
      lastSyncedAt: res.lastSyncedAt,
      concepts: res.concepts,
      logicCards: res.logicCards,
      baselineConcepts: res.baselineConcepts,
      baselineLogic: res.baselineLogic,
      repoConfig: res.repoConfig,
      contributions: res.contributions,
      dagReport: res.dagReport,
      validationReport: res.validationReport,
      draftChanges: res.draftChanges,
      selectedNodeId: keepSelectedNode,
      selectedLogicId: keepSelectedLogic,
      chatConceptId: keepChatConcept,
      externalSyncSeq: options?.isEcho ? state.externalSyncSeq : state.externalSyncSeq + 1,
      lastBridgeError: options?.preserveError ? state.lastBridgeError : null,
    });
  },

  hydrateWorkspace: async (externalSignal) => {
    activeHydrateAbortController?.abort();
    const controller = new AbortController();
    activeHydrateAbortController = controller;
    if (externalSignal) {
      if (externalSignal.aborted) {
        controller.abort();
        return;
      }
      externalSignal.addEventListener('abort', () => controller.abort(), { once: true });
    }
    const runId = ++hydrateRunSeq;
    const startRev = mutationRevision;

    const isStale = () =>
      controller.signal.aborted || runId !== hydrateRunSeq || mutationRevision !== startRev;

    if (isTauriRuntime()) {
      try {
        const res = await loadWorkspaceFromTauriOrServerSeed(controller.signal);
        if (isStale()) {
          if (!get().hydrated) set({ hydrated: true });
          return;
        }
        if (res) {
          get().applyTauriWorkspaceState(res);
          return;
        }
      } catch (err) {
        if (isStale()) return;
        set({
          hydrated: true,
          lastBridgeError: formatBridgeError(err, '读取本地沙盒工作区失败。'),
        });
        return;
      }
      if (!isStale()) {
        set({ hydrated: true });
      }
      return;
    }

    if (!hasSavedBrowserState()) {
      const serverSeed = await loadWorkspaceFromTauriOrServerSeed(controller.signal);
      if (isStale()) {
        if (!get().hydrated) set({ hydrated: true });
        return;
      }
      if (serverSeed) {
        persistLocalData({
          concepts: serverSeed.concepts,
          logicCards: serverSeed.logicCards,
          baselineConcepts: serverSeed.baselineConcepts,
          baselineLogic: serverSeed.baselineLogic,
          repoConfig: get().repoConfig,
          contributions: get().contributions,
          lastSyncedAt: null,
        });
        get().applyTauriWorkspaceState(serverSeed);
        return;
      }
    }

    if (!isStale()) {
      set({ hydrated: true });
    }
  },

  setWorkspaceDir: async (dir) => {
    if (!isTauriRuntime()) return;
    const rev = bumpMutationRevision();
    try {
      const res = await setTauriWorkspaceDir(dir);
      if (mutationRevision === rev) {
        get().applyTauriWorkspaceState(res);
      }
    } catch (err) {
      if (mutationRevision === rev) {
        set({ lastBridgeError: formatBridgeError(err, '切换工作区目录失败。') });
      }
      throw err;
    }
  },

  setActiveTab: (tab) => set({ activeTab: tab }),
  setGraphViewMode: (mode) => set({ graphViewMode: mode }),
  setGraphDirection: (dir) => set({ graphDirection: dir }),
  setSubtreeHops: (hops) => set({ subtreeHops: hops }),
  selectNode: (nodeId, openSheet = true) =>
    set({
      selectedNodeId: nodeId,
      mobileSheetOpen: nodeId ? openSheet : false,
    }),
  selectLogicCard: (logicId) => set({ selectedLogicId: logicId }),
  setSubmitModalOpen: (open) => set({ submitModalOpen: open }),
  setMobileSheetOpen: (open) => set({ mobileSheetOpen: open }),

  setChatRoleId: (chatRoleId) => set({ chatRoleId }),
  setChatModel: (chatModel) => set({ chatModel }),
  setChatConceptId: (chatConceptId) => set({ chatConceptId }),
  appendChatMessage: (msg) =>
    set((state) => ({ chatMessages: [...state.chatMessages, msg] })),
  updateLastAssistantMessage: (text) =>
    set((state) => {
      if (state.chatMessages.length === 0) return state;
      const next = [...state.chatMessages];
      const last = next[next.length - 1];
      if (last.role === 'assistant') {
        next[next.length - 1] = { ...last, text };
      }
      return { chatMessages: next };
    }),
  clearChatMessages: () => set({ chatMessages: [] }),

  updateConcept: (originalId, updated) => {
    const state = get();
    const targetId = updated.id.trim();
    if (
      targetId &&
      targetId !== originalId &&
      state.concepts.some((c) => c.id === targetId)
    ) {
      set({
        lastBridgeError: `已存在 ID 为「${targetId}」的概念卡片，请改用其他 ID。`,
      });
      return;
    }

    const rev = bumpMutationRevision();
    const prevSnapshot = captureRollbackSnapshot();
    const normalizedUpdated =
      targetId && targetId !== updated.id ? { ...updated, id: targetId } : updated;
    const concepts = state.concepts.map((c) => (c.id === originalId ? normalizedUpdated : c));
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set({
      concepts,
      selectedNodeId:
        state.selectedNodeId === originalId ? normalizedUpdated.id : state.selectedNodeId,
      lastBridgeError: null,
      ...computed,
    });

    if (isTauriRuntime()) {
      saveConceptInTauri(originalId, normalizedUpdated)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res, { isEcho: true });
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '保存概念卡片失败，已恢复本地磁盘状态。');
        });
    }
  },

  createConcept: (title = '新概念') => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const existingIds = new Set(state.concepts.map((c) => c.id));
    const baseId = slugifyTerm(title);
    let uniqueId = baseId;
    let counter = 2;
    while (existingIds.has(uniqueId)) {
      uniqueId = `${baseId}_${counter++}`;
    }

    const newCard: ConceptCard = {
      id: uniqueId,
      title: title.trim() || '新概念',
      status: 'active',
      aliases: [],
      definition: '',
      anchorCriterion: '',
      examples: [
        {
          id: `ex_init_${Date.now()}`,
          kind: 'negative',
          content: '',
          reason: '',
        },
      ],
      dialogues: [],
    };

    const concepts = [newCard, ...state.concepts];
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );

    set({
      concepts,
      selectedNodeId: newCard.id,
      activeTab: 'graph',
      mobileSheetOpen: true,
      ...computed,
    });

    if (isTauriRuntime()) {
      saveConceptInTauri(null, newCard)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res, { isEcho: true });
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '创建概念卡片失败，已恢复本地磁盘状态。');
        });
    }
    return newCard;
  },

  claimRedLink: (term) => {
    const state = get();
    const cleanTerm = term.trim();
    const existing = state.concepts.find((c) => c.title.trim() === cleanTerm);
    if (existing) {
      set({
        selectedNodeId: existing.id,
        activeTab: 'graph',
        mobileSheetOpen: true,
      });
      return existing;
    }

    if (!isTauriRuntime()) {
      return get().createConcept(term);
    }

    const rev = bumpMutationRevision();
    const prevSnapshot = captureRollbackSnapshot();
    const existingIds = new Set(state.concepts.map((c) => c.id));
    const baseId = slugifyTerm(cleanTerm || 'term');
    let uniqueId = baseId;
    let counter = 2;
    while (existingIds.has(uniqueId)) {
      uniqueId = `${baseId}_${counter++}`;
    }

    const optimisticCard: ConceptCard = {
      id: uniqueId,
      title: cleanTerm,
      status: 'active',
      aliases: [],
      definition: '',
      anchorCriterion: '',
      examples: [
        {
          id: `ex_init_${uniqueId}`,
          kind: 'negative',
          content: '',
          reason: '',
        },
      ],
      dialogues: [],
    };

    if (cleanTerm) {
      const concepts = [optimisticCard, ...state.concepts];
      const computed = recomputeAndPersist(
        concepts,
        state.logicCards,
        state.baselineConcepts,
        state.baselineLogic,
        state.repoConfig,
        state.contributions,
        state.lastSyncedAt
      );
      set({
        concepts,
        selectedNodeId: optimisticCard.id,
        activeTab: 'graph',
        mobileSheetOpen: true,
        ...computed,
      });
    }

    claimRedLinkInTauri(term)
      .then(({ card, state: nextState }) => {
        if (mutationRevision === rev) {
          get().applyTauriWorkspaceState(nextState);
          set({ selectedNodeId: card.id, activeTab: 'graph', mobileSheetOpen: true });
        }
      })
      .catch((err) => {
        rollbackTauriMutation(rev, prevSnapshot, err, '认领红链词条失败，已恢复本地磁盘状态。');
      });

    return optimisticCard;
  },

  deleteConcept: (id) => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const concepts = state.concepts.filter((c) => c.id !== id);
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    const nextSelected =
      state.selectedNodeId === id ? concepts[0]?.id || null : state.selectedNodeId;
    set({
      concepts,
      selectedNodeId: nextSelected,
      ...computed,
    });

    if (isTauriRuntime()) {
      deleteConceptInTauri(id)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '删除概念卡片失败，已恢复本地磁盘状态。');
        });
    }
  },

  revertConceptDraft: (id) => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const baseMd = state.baselineConcepts[id];
    let concepts: ConceptCard[];
    if (baseMd === undefined) {
      concepts = state.concepts.filter((c) => c.id !== id);
    } else {
      const restored = parseConceptMarkdown(baseMd, id);
      const exists = state.concepts.some((c) => c.id === id);
      concepts = exists
        ? state.concepts.map((c) => (c.id === id ? restored : c))
        : [restored, ...state.concepts];
    }
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    const nextSelected =
      state.selectedNodeId === id && baseMd === undefined
        ? concepts[0]?.id || null
        : state.selectedNodeId;
    set((curr) => ({
      concepts,
      selectedNodeId: nextSelected,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));

    if (isTauriRuntime()) {
      revertDraftInTauri('concept', id)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '撤销概念草稿失败，已恢复本地磁盘状态。');
        });
    }
  },

  updateLogicCard: (originalId, updated) => {
    const state = get();
    const targetId = updated.id.trim();
    if (
      targetId &&
      targetId !== originalId &&
      state.logicCards.some((l) => l.id === targetId)
    ) {
      set({
        lastBridgeError: `已存在 ID 为「${targetId}」的逻辑推理卡片，请改用其他 ID。`,
      });
      return;
    }

    const rev = bumpMutationRevision();
    const prevSnapshot = captureRollbackSnapshot();
    const normalizedUpdated =
      targetId && targetId !== updated.id ? { ...updated, id: targetId } : updated;
    const logicCards = state.logicCards.map((l) => (l.id === originalId ? normalizedUpdated : l));
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set({
      logicCards,
      selectedLogicId:
        state.selectedLogicId === originalId ? normalizedUpdated.id : state.selectedLogicId,
      lastBridgeError: null,
      ...computed,
    });

    if (isTauriRuntime()) {
      saveLogicInTauri(originalId, normalizedUpdated)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res, { isEcho: true });
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '保存逻辑卡片失败，已恢复本地磁盘状态。');
        });
    }
  },

  createLogicCard: () => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const existingIds = new Set(state.logicCards.map((l) => l.id));
    let idx = state.logicCards.length + 1;
    let uniqueId = `logic_case_${idx}`;
    while (existingIds.has(uniqueId)) {
      uniqueId = `logic_case_${++idx}`;
    }

    const newCard: LogicCard = {
      id: uniqueId,
      title: '新建逻辑推理卡片',
      category: 'concept_axiom_deduction',
      relatedConcepts: [],
      premise: '',
      steps: ['', ''],
      conclusion: '',
    };

    const logicCards = [newCard, ...state.logicCards];
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set({
      logicCards,
      selectedLogicId: newCard.id,
      activeTab: 'logic',
      ...computed,
    });

    if (isTauriRuntime()) {
      saveLogicInTauri(null, newCard)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res, { isEcho: true });
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '创建逻辑卡片失败，已恢复本地磁盘状态。');
        });
    }
    return newCard;
  },

  deleteLogicCard: (id) => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const logicCards = state.logicCards.filter((l) => l.id !== id);
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set({
      logicCards,
      selectedLogicId:
        state.selectedLogicId === id ? logicCards[0]?.id || null : state.selectedLogicId,
      ...computed,
    });

    if (isTauriRuntime()) {
      deleteLogicInTauri(id)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '删除逻辑卡片失败，已恢复本地磁盘状态。');
        });
    }
  },

  revertLogicDraft: (id) => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const baseMd = state.baselineLogic[id];
    let logicCards: LogicCard[];
    if (baseMd === undefined) {
      logicCards = state.logicCards.filter((l) => l.id !== id);
    } else {
      const restored = parseLogicMarkdown(baseMd, id);
      const exists = state.logicCards.some((l) => l.id === id);
      logicCards = exists
        ? state.logicCards.map((l) => (l.id === id ? restored : l))
        : [restored, ...state.logicCards];
    }
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set((curr) => ({
      logicCards,
      selectedLogicId:
        state.selectedLogicId === id && baseMd === undefined
          ? logicCards[0]?.id || null
          : state.selectedLogicId,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));

    if (isTauriRuntime()) {
      revertDraftInTauri('logic', id)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '撤销逻辑草稿失败，已恢复本地磁盘状态。');
        });
    }
  },

  revertAllDrafts: () => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const concepts = Object.entries(state.baselineConcepts).map(([id, md]) =>
      parseConceptMarkdown(md, id)
    );
    const logicCards = Object.entries(state.baselineLogic).map(([id, md]) =>
      parseLogicMarkdown(md, id)
    );
    const computed = recomputeAndPersist(
      concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set((curr) => ({
      concepts,
      logicCards,
      selectedNodeId:
        state.selectedNodeId &&
        !isRedLinkNodeId(state.selectedNodeId) &&
        concepts.some((c) => c.id === state.selectedNodeId)
          ? state.selectedNodeId
          : concepts[0]?.id || null,
      selectedLogicId: logicCards[0]?.id || null,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));

    if (isTauriRuntime()) {
      revertAllDraftsInTauri()
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '撤销全部草稿失败，已恢复本地磁盘状态。');
        });
    }
  },

  importCorpusDir: async (sourceDir) => {
    if (!isTauriRuntime()) {
      throw new Error('目录导入仅在桌面/移动端原生沙盒环境中可用，浏览器模式请直接多选 .md 文件导入。');
    }
    const rev = bumpMutationRevision();
    const res = await importCorpusDirInTauri(sourceDir);
    if (mutationRevision === rev) {
      get().applyTauriWorkspaceState(res.state);
    }
    return { concepts: res.importedConcepts, logic: res.importedLogic };
  },

  importMarkdownFiles: async (files) => {
    if (files.length === 0) {
      throw new Error('请至少选择 1 个 Markdown 文件进行导入。');
    }
    const rev = bumpMutationRevision();
    if (isTauriRuntime()) {
      const res = await importMarkdownFilesInTauri(files);
      if (mutationRevision === rev) {
        get().applyTauriWorkspaceState(res.state);
      }
      return { concepts: res.importedConcepts, logic: res.importedLogic };
    }

    const state = get();
    const conceptsMap = new Map(state.concepts.map((c) => [c.id, c]));
    const logicMap = new Map(state.logicCards.map((l) => [l.id, l]));
    let importedConcepts = 0;
    let importedLogic = 0;

    for (const file of files) {
      const stem = file.filename.replace(/\.md$/i, '').trim() || 'imported';
      if (file.kind === 'logic') {
        const parsed = parseLogicMarkdown(file.content, stem);
        if (!parsed.id.trim()) {
          parsed.id = `logic_${slugifyTerm(parsed.title || stem)}`;
        }
        logicMap.set(parsed.id, parsed);
        importedLogic += 1;
      } else {
        const parsed = parseConceptMarkdown(file.content, stem);
        if (!parsed.id.trim()) {
          parsed.id = slugifyTerm(parsed.title || stem);
        }
        conceptsMap.set(parsed.id, parsed);
        importedConcepts += 1;
      }
    }

    const concepts = Array.from(conceptsMap.values());
    const logicCards = Array.from(logicMap.values());
    const computed = recomputeAndPersist(
      concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set((curr) => ({
      concepts,
      logicCards,
      selectedNodeId: concepts[0]?.id || state.selectedNodeId,
      selectedLogicId: logicCards[0]?.id || state.selectedLogicId,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));
    return { concepts: importedConcepts, logic: importedLogic };
  },

  exportCorpusDir: async (targetDir) => {
    if (!isTauriRuntime()) return null;
    return exportCorpusDirInTauri(targetDir);
  },

  exportJsonlBundle: async (outDir) => {
    const state = get();
    return exportJsonlBundleViaBridge(
      state.concepts,
      state.logicCards,
      state.dagReport,
      state.validationReport,
      outDir
    );
  },

  updateRepoConfig: (patch) => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const repoConfig = normalizeRepoConfig({ ...state.repoConfig, ...patch });
    const computed = recomputeAndPersist(
      state.concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set({ repoConfig, ...computed });

    if (isTauriRuntime()) {
      saveRepoConfigInTauri(repoConfig)
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res, { isEcho: true });
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '保存仓库配置失败，已恢复原配置。');
        });
    }
  },

  applySyncedSnapshot: (conceptFiles, logicFiles, overwriteDirty = false) => {
    bumpMutationRevision();
    const state = get();
    const dirtyConcepts = new Set(
      state.draftChanges.filter((d) => d.cardType === 'concept').map((d) => d.cardId)
    );
    const dirtyLogic = new Set(
      state.draftChanges.filter((d) => d.cardType === 'logic').map((d) => d.cardId)
    );

    const incomingConcepts = new Map<string, ConceptCard>();
    const newBaselineConcepts: Record<string, string> = {};
    for (const f of conceptFiles) {
      const card = parseConceptMarkdown(f.content, f.id);
      newBaselineConcepts[card.id] = serializeConceptMarkdown(card);
      incomingConcepts.set(card.id, card);
    }

    const incomingLogic = new Map<string, LogicCard>();
    const newBaselineLogic: Record<string, string> = {};
    for (const f of logicFiles) {
      const card = parseLogicMarkdown(f.content, f.id);
      newBaselineLogic[card.id] = serializeLogicMarkdown(card);
      incomingLogic.set(card.id, card);
    }

    const existingConcepts = new Map(state.concepts.map((c) => [c.id, c]));
    const existingLogic = new Map(state.logicCards.map((l) => [l.id, l]));
    const preservedDirtyIds: string[] = [];

    const mergedConcepts: ConceptCard[] = [];
    for (const [id, upCard] of incomingConcepts.entries()) {
      if (!overwriteDirty && dirtyConcepts.has(id)) {
        preservedDirtyIds.push(id);
        const local = existingConcepts.get(id);
        if (local) mergedConcepts.push(local);
        continue;
      }
      mergedConcepts.push(upCard);
    }
    for (const [id, local] of existingConcepts.entries()) {
      if (!incomingConcepts.has(id) && !overwriteDirty && dirtyConcepts.has(id)) {
        preservedDirtyIds.push(id);
        mergedConcepts.push(local);
      }
    }

    const mergedLogic: LogicCard[] = [];
    for (const [id, upCard] of incomingLogic.entries()) {
      if (!overwriteDirty && dirtyLogic.has(id)) {
        preservedDirtyIds.push(id);
        const local = existingLogic.get(id);
        if (local) mergedLogic.push(local);
        continue;
      }
      mergedLogic.push(upCard);
    }
    for (const [id, local] of existingLogic.entries()) {
      if (!incomingLogic.has(id) && !overwriteDirty && dirtyLogic.has(id)) {
        preservedDirtyIds.push(id);
        mergedLogic.push(local);
      }
    }

    const syncedAt = new Date().toISOString();
    const computed = recomputeAndPersist(
      mergedConcepts,
      mergedLogic,
      newBaselineConcepts,
      newBaselineLogic,
      state.repoConfig,
      state.contributions,
      syncedAt
    );

    set((curr) => ({
      concepts: mergedConcepts,
      logicCards: mergedLogic,
      baselineConcepts: newBaselineConcepts,
      baselineLogic: newBaselineLogic,
      lastSyncedAt: syncedAt,
      selectedNodeId:
        state.selectedNodeId && mergedConcepts.some((c) => c.id === state.selectedNodeId)
          ? state.selectedNodeId
          : mergedConcepts[0]?.id || null,
      selectedLogicId:
        state.selectedLogicId && mergedLogic.some((l) => l.id === state.selectedLogicId)
          ? state.selectedLogicId
          : mergedLogic[0]?.id || null,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));

    return { preservedDirtyIds };
  },

  markDraftsCommitted: (record, committedChanges) => {
    bumpMutationRevision();
    const state = get();
    const changesToPromote = committedChanges ?? state.draftChanges;
    const nextBaselineConcepts = { ...state.baselineConcepts };
    const nextBaselineLogic = { ...state.baselineLogic };
    for (const ch of changesToPromote) {
      if (ch.cardType === 'concept') {
        if (ch.action === 'deleted') {
          delete nextBaselineConcepts[ch.cardId];
        } else {
          nextBaselineConcepts[ch.cardId] = ch.afterContent;
        }
      } else {
        if (ch.action === 'deleted') {
          delete nextBaselineLogic[ch.cardId];
        } else {
          nextBaselineLogic[ch.cardId] = ch.afterContent;
        }
      }
    }
    const contributions = [record, ...state.contributions];
    const computed = recomputeAndPersist(
      state.concepts,
      state.logicCards,
      nextBaselineConcepts,
      nextBaselineLogic,
      state.repoConfig,
      contributions,
      state.lastSyncedAt
    );
    set({
      baselineConcepts: nextBaselineConcepts,
      baselineLogic: nextBaselineLogic,
      contributions,
      ...computed,
    });
  },

  applyContributionStatuses: (updated) => {
    const state = get();
    const computed = recomputeAndPersist(
      state.concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      updated,
      state.lastSyncedAt
    );
    set({
      contributions: updated,
      ...computed,
    });
  },

  refreshContributionStatuses: async () => {
    const startRev = mutationRevision;
    const state = get();
    const startWorkspace = state.sandboxRootPath;
    const res = await refreshContributionStatusesViaBridge(
      state.repoConfig,
      state.contributions
    );
    if (res.mode === 'tauri') {
      const curr = get();
      if (curr.sandboxRootPath !== startWorkspace) {
        return;
      }
      if (mutationRevision === startRev) {
        curr.applyTauriWorkspaceState(res.state);
      } else {
        curr.applyContributionStatuses(res.state.contributions);
      }
    } else {
      get().applyContributionStatuses(res.updated);
    }
  },

  resetToSeedCorpus: () => {
    const rev = bumpMutationRevision();
    const state = get();
    const prevSnapshot = captureRollbackSnapshot();
    const seed = getBundledSeedCorpus();
    const base = computeBaselineMap(seed.concepts, seed.logicCards);
    const computed = recomputeAndPersist(
      seed.concepts,
      seed.logicCards,
      base.baselineConcepts,
      base.baselineLogic,
      state.repoConfig,
      state.contributions,
      state.lastSyncedAt
    );
    set((curr) => ({
      concepts: seed.concepts,
      logicCards: seed.logicCards,
      baselineConcepts: base.baselineConcepts,
      baselineLogic: base.baselineLogic,
      selectedNodeId: seed.concepts[0]?.id || null,
      selectedLogicId: seed.logicCards[0]?.id || null,
      externalSyncSeq: curr.externalSyncSeq + 1,
      ...computed,
    }));

    if (isTauriRuntime()) {
      resetToSeedInTauri()
        .then((res) => {
          if (mutationRevision === rev) {
            get().applyTauriWorkspaceState(res);
          }
        })
        .catch((err) => {
          rollbackTauriMutation(rev, prevSnapshot, err, '重置示范语料失败，已恢复本地磁盘状态。');
        });
    }
  },
  };
});
