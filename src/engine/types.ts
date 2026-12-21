export type ConceptStatus = 'active' | 'anchor';

export type DialogueType =
  | 'recursive_unpacking'
  | 'boundary_probe'
  | 'disambiguation'
  | 'de_labeling';

export const DIALOGUE_TYPE_LABELS: Record<DialogueType, string> = {
  recursive_unpacking: '递归下钻',
  boundary_probe: '边界压测',
  disambiguation: '近义切割',
  de_labeling: '去标签化',
};

export const DIALOGUE_TYPE_DESCRIPTIONS: Record<DialogueType, string> = {
  recursive_unpacking: '顺着定义中的核心关键词继续向下拆解机制',
  boundary_probe: '使用极端案例或边界条件对定义进行压力测试',
  disambiguation: '与易混淆的近义词进行精确区分切割',
  de_labeling: '剥离宏大标签或情绪化帽子，还原可观测底层机制',
};

export interface BoundaryExample {
  id: string;
  kind: 'positive' | 'negative';
  content: string;
  reason: string;
}

export interface DialogueTurn {
  id: string;
  role: 'user' | 'assistant';
  content: string;
}

export interface DialogueBranch {
  id: string;
  title: string;
  type: DialogueType;
  turns: DialogueTurn[];
}

export interface ConceptCard {
  id: string;
  title: string;
  status: ConceptStatus;
  aliases: string[];
  definition: string;
  anchorCriterion: string;
  examples: BoundaryExample[];
  dialogues: DialogueBranch[];
  rawMarkdown?: string;
}

export type LogicCategory =
  | 'deduction'
  | 'induction_abduction'
  | 'causality'
  | 'fallacy'
  | 'concept_axiom_deduction';

export const LOGIC_CATEGORY_LABELS: Record<LogicCategory, string> = {
  concept_axiom_deduction: '公理组合推导',
  deduction: '演绎与条件推理',
  induction_abduction: '归纳与溯因',
  causality: '因果与变量控制',
  fallacy: '逻辑谬误识别',
};

export interface LogicCard {
  id: string;
  title: string;
  category: LogicCategory;
  relatedConcepts: string[];
  premise: string;
  steps: string[];
  conclusion: string;
  rawMarkdown?: string;
}

export interface DagEdgeInfo {
  id: string;
  source: string; // dependent concept id (e.g. "knowledge")
  target: string; // dependency concept id or redlink id (e.g. "experience" or "redlink:行动")
  targetTerm: string;
  isRedLink: boolean;
  inCycle: boolean;
}

export interface DagNodeInfo {
  id: string;
  title: string;
  isRedLink: boolean;
  status: ConceptStatus | 'redlink';
  depth: number;
  dependencies: string[]; // resolved node IDs that this node depends on
  dependents: string[]; // node IDs that depend on this node
  inCycle: boolean;
  citationCount: number; // total citations across definitions, examples, dialogues, logic cards
}

export interface RedLinkEntry {
  term: string;
  nodeId: string;
  citationCount: number;
  citedByConcepts: Array<{ id: string; title: string; inDefinition: boolean }>;
  citedByLogic: Array<{ id: string; title: string }>;
}

export interface CycleInfo {
  nodeIds: string[];
  titles: string[];
  pathDisplay: string; // e.g. "知识 → 经验 → 知识"
}

export interface DagReport {
  nodes: Record<string, DagNodeInfo>;
  edges: DagEdgeInfo[];
  cycles: CycleInfo[];
  cyclicNodeIds: Set<string>;
  cyclicEdgeIds: Set<string>;
  redLinks: RedLinkEntry[];
  maxDepth: number;
  depthDistribution: Record<number, number>;
  termToNodeId: Record<string, string>;
}

export type ValidationSeverity = 'error' | 'warning' | 'info';

export interface ValidationIssue {
  id: string;
  cardType: 'concept' | 'logic';
  cardId: string;
  cardTitle: string;
  severity: ValidationSeverity;
  code: string;
  message: string;
  suggestion?: string;
}

export interface ValidationReport {
  issues: ValidationIssue[];
  byCardId: Record<string, ValidationIssue[]>;
  errorCount: number;
  warningCount: number;
  infoCount: number;
  canSubmit: boolean;
}

export interface ChatMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface JsonlTrainingSample {
  messages: ChatMessage[];
  metadata: {
    source_type: 'concept_qa' | 'recursive_dialogue' | 'logic_reasoning';
    card_id: string;
    card_title: string;
    subtype?: string;
  };
}

export interface ExportStats {
  totalConcepts: number;
  validConcepts: number;
  anchorCount: number;
  maxDepth: number;
  redLinkCount: number;
  totalLogicCards: number;
  validLogicCards: number;
  totalDialogueTurns: number;
  qaSamples: number;
  dialogueSamples: number;
  logicSamples: number;
  mergedSamples: number;
  estimatedTokens: number;
}

export interface ExportDatasetBundle {
  conceptsQaJsonl: string;
  recursiveDialoguesJsonl: string;
  logicReasoningJsonl: string;
  datasetMergedJsonl: string;
  stats: ExportStats;
}

export type GitPlatform = 'github' | 'gitee';

export interface RepoConfig {
  platform: GitPlatform;
  owner: string;
  repo: string;
  baseBranch: string;
  conceptsDir: string;
  logicDir: string;
  oauthClientId: string;
  oauthClientSecret?: string;
  token: string;
  username: string;
  apiBaseUrl?: string;
  oauthBaseUrl?: string;
}

export interface DraftChange {
  path: string;
  cardType: 'concept' | 'logic';
  cardId: string;
  title: string;
  action: 'added' | 'modified' | 'deleted';
  beforeContent: string;
  afterContent: string;
}

export interface ContributionRecord {
  id: string;
  timestamp: string;
  platform: GitPlatform;
  repoFullName: string;
  branchName: string;
  prUrl: string;
  prNumber?: number;
  title: string;
  changedCount: number;
  status: 'submitted' | 'open' | 'merged' | 'closed' | 'exported_local';
}

export interface SubmitPipelineStep {
  key: string;
  label: string;
  status: 'pending' | 'running' | 'done' | 'error';
  detail?: string;
}
