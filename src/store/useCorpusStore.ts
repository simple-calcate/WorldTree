import { create } from 'zustand';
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
}

const DEFAULT_REPO_CONFIG: RepoConfig = {
  platform: 'github',
  owner: '',
  repo: '',
  baseBranch: 'main',
  conceptsDir: 'concepts',
  logicDir: 'logic',
  oauthClientId: '',
  token: '',
  username: '',
};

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
          repoConfig: { ...DEFAULT_REPO_CONFIG, ...(parsed.repoConfig || {}) },
          contributions: Array.isArray(parsed.contributions) ? parsed.contributions : [],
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
    repoConfig: DEFAULT_REPO_CONFIG,
    contributions: [],
  };
}

function persistLocalData(data: PersistedLocalData) {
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

interface CorpusStoreState {
  activeTab: WorkspaceTab;
  graphViewMode: GraphViewMode;
  graphDirection: GraphDirection;
  subtreeHops: number; // 1, 2, or 99 (all)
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
    logicFiles: Array<{ id: string; content: string }>
  ) => void;
  markDraftsCommitted: (record: ContributionRecord) => void;
  resetToSeedCorpus: () => void;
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
  contributions: ContributionRecord[]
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
  });
  return { dagReport, validationReport, draftChanges };
}

export const useCorpusStore = create<CorpusStoreState>((set, get) => ({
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
    const concepts = state.concepts.map((c) => (c.id === originalId ? updated : c));
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    set({
      concepts,
      selectedNodeId: state.selectedNodeId === originalId ? updated.id : state.selectedNodeId,
      ...computed,
    });
  },

  createConcept: (title = '新概念') => {
    const state = get();
    const existingIds = new Set(state.concepts.map((c) => c.id));
    let baseId = slugifyTerm(title);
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
      state.contributions
    );

    set({
      concepts,
      selectedNodeId: newCard.id,
      activeTab: 'graph',
      mobileSheetOpen: true,
      ...computed,
    });
    return newCard;
  },

  claimRedLink: (term) => {
    const state = get();
    // If already exists by title, focus it instead
    const existing = state.concepts.find((c) => c.title.trim() === term.trim());
    if (existing) {
      set({
        selectedNodeId: existing.id,
        activeTab: 'graph',
        mobileSheetOpen: true,
      });
      return existing;
    }
    return get().createConcept(term);
  },

  deleteConcept: (id) => {
    const state = get();
    const concepts = state.concepts.filter((c) => c.id !== id);
    const computed = recomputeAndPersist(
      concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    const nextSelected =
      state.selectedNodeId === id ? concepts[0]?.id || null : state.selectedNodeId;
    set({
      concepts,
      selectedNodeId: nextSelected,
      ...computed,
    });
  },

  revertConceptDraft: (id) => {
    const state = get();
    const baseMd = state.baselineConcepts[id];
    let concepts: ConceptCard[];
    if (baseMd === undefined) {
      // Newly created draft -> delete it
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
      state.contributions
    );
    const nextSelected =
      state.selectedNodeId === id && baseMd === undefined
        ? concepts[0]?.id || null
        : state.selectedNodeId;
    set({ concepts, selectedNodeId: nextSelected, ...computed });
  },

  updateLogicCard: (originalId, updated) => {
    const state = get();
    const logicCards = state.logicCards.map((l) => (l.id === originalId ? updated : l));
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    set({
      logicCards,
      selectedLogicId: state.selectedLogicId === originalId ? updated.id : state.selectedLogicId,
      ...computed,
    });
  },

  createLogicCard: () => {
    const state = get();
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
      state.contributions
    );
    set({
      logicCards,
      selectedLogicId: newCard.id,
      activeTab: 'logic',
      ...computed,
    });
    return newCard;
  },

  deleteLogicCard: (id) => {
    const state = get();
    const logicCards = state.logicCards.filter((l) => l.id !== id);
    const computed = recomputeAndPersist(
      state.concepts,
      logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    set({
      logicCards,
      selectedLogicId: state.selectedLogicId === id ? logicCards[0]?.id || null : state.selectedLogicId,
      ...computed,
    });
  },

  revertLogicDraft: (id) => {
    const state = get();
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
      state.contributions
    );
    set({
      logicCards,
      selectedLogicId:
        state.selectedLogicId === id && baseMd === undefined
          ? logicCards[0]?.id || null
          : state.selectedLogicId,
      ...computed,
    });
  },

  revertAllDrafts: () => {
    const state = get();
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
      state.contributions
    );
    set({
      concepts,
      logicCards,
      selectedNodeId:
        state.selectedNodeId && !isRedLinkNodeId(state.selectedNodeId) && concepts.some((c) => c.id === state.selectedNodeId)
          ? state.selectedNodeId
          : concepts[0]?.id || null,
      selectedLogicId: logicCards[0]?.id || null,
      ...computed,
    });
  },

  updateRepoConfig: (patch) => {
    const state = get();
    const repoConfig = { ...state.repoConfig, ...patch };
    const computed = recomputeAndPersist(
      state.concepts,
      state.logicCards,
      state.baselineConcepts,
      state.baselineLogic,
      repoConfig,
      state.contributions
    );
    set({ repoConfig, ...computed });
  },

  applySyncedSnapshot: (conceptFiles, logicFiles) => {
    const state = get();
    const concepts = conceptFiles.map((f) => parseConceptMarkdown(f.content, f.id));
    const logicCards = logicFiles.map((f) => parseLogicMarkdown(f.content, f.id));
    const base = computeBaselineMap(concepts, logicCards);
    const computed = recomputeAndPersist(
      concepts,
      logicCards,
      base.baselineConcepts,
      base.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    set({
      concepts,
      logicCards,
      baselineConcepts: base.baselineConcepts,
      baselineLogic: base.baselineLogic,
      selectedNodeId: concepts[0]?.id || null,
      selectedLogicId: logicCards[0]?.id || null,
      ...computed,
    });
  },

  markDraftsCommitted: (record) => {
    const state = get();
    const base = computeBaselineMap(state.concepts, state.logicCards);
    const contributions = [record, ...state.contributions];
    const computed = recomputeAndPersist(
      state.concepts,
      state.logicCards,
      base.baselineConcepts,
      base.baselineLogic,
      state.repoConfig,
      contributions
    );
    set({
      baselineConcepts: base.baselineConcepts,
      baselineLogic: base.baselineLogic,
      contributions,
      ...computed,
    });
  },

  resetToSeedCorpus: () => {
    const state = get();
    const seed = getBundledSeedCorpus();
    const base = computeBaselineMap(seed.concepts, seed.logicCards);
    const computed = recomputeAndPersist(
      seed.concepts,
      seed.logicCards,
      base.baselineConcepts,
      base.baselineLogic,
      state.repoConfig,
      state.contributions
    );
    set({
      concepts: seed.concepts,
      logicCards: seed.logicCards,
      baselineConcepts: base.baselineConcepts,
      baselineLogic: base.baselineLogic,
      selectedNodeId: seed.concepts[0]?.id || null,
      selectedLogicId: seed.logicCards[0]?.id || null,
      ...computed,
    });
  },
}));
