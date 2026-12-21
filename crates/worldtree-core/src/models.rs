use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ConceptStatus {
    #[default]
    #[serde(rename = "active", alias = "seed", alias = "draft")]
    Active,
    #[serde(rename = "anchor")]
    Anchor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DialogueType {
    RecursiveUnpacking,
    #[default]
    BoundaryProbe,
    Disambiguation,
    DeLabeling,
}

impl DialogueType {
    pub fn label(self) -> &'static str {
        match self {
            Self::RecursiveUnpacking => "递归下钻",
            Self::BoundaryProbe => "边界压测",
            Self::Disambiguation => "近义切割",
            Self::DeLabeling => "去标签化",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::RecursiveUnpacking => "顺着定义中的核心关键词继续向下拆解机制",
            Self::BoundaryProbe => "使用极端案例或边界条件对定义进行压力测试",
            Self::Disambiguation => "与易混淆的近义词进行精确区分切割",
            Self::DeLabeling => "剥离宏大标签或情绪化帽子，还原可观测底层机制",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::RecursiveUnpacking => "recursive_unpacking",
            Self::BoundaryProbe => "boundary_probe",
            Self::Disambiguation => "disambiguation",
            Self::DeLabeling => "de_labeling",
        }
    }

    pub fn from_str_lossy(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "recursive_unpacking" => Some(Self::RecursiveUnpacking),
            "boundary_probe" => Some(Self::BoundaryProbe),
            "disambiguation" => Some(Self::Disambiguation),
            "de_labeling" => Some(Self::DeLabeling),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ExampleKind {
    Positive,
    #[default]
    Negative,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryExample {
    pub id: String,
    pub kind: ExampleKind,
    pub content: String,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DialogueRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogueTurn {
    pub id: String,
    pub role: DialogueRole,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DialogueBranch {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub branch_type: DialogueType,
    pub turns: Vec<DialogueTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConceptCard {
    pub id: String,
    pub title: String,
    pub status: ConceptStatus,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub definition: String,
    #[serde(default)]
    pub anchor_criterion: String,
    #[serde(default)]
    pub examples: Vec<BoundaryExample>,
    #[serde(default)]
    pub dialogues: Vec<DialogueBranch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_markdown: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LogicType {
    Deduction,
    #[serde(alias = "induction")]
    InductionAbduction,
    Causality,
    Fallacy,
    #[default]
    ConceptAxiomDeduction,
}

pub type LogicCategory = LogicType;

impl LogicType {
    pub fn label(self) -> &'static str {
        match self {
            Self::ConceptAxiomDeduction => "公理组合推导",
            Self::Deduction => "演绎与条件推理",
            Self::InductionAbduction => "归纳与溯因",
            Self::Causality => "因果与变量控制",
            Self::Fallacy => "逻辑谬误识别",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deduction => "deduction",
            Self::InductionAbduction => "induction_abduction",
            Self::Causality => "causality",
            Self::Fallacy => "fallacy",
            Self::ConceptAxiomDeduction => "concept_axiom_deduction",
        }
    }

    pub fn from_str_lossy(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "deduction" => Some(Self::Deduction),
            "induction_abduction" | "induction" => Some(Self::InductionAbduction),
            "causality" => Some(Self::Causality),
            "fallacy" => Some(Self::Fallacy),
            "concept_axiom_deduction" => Some(Self::ConceptAxiomDeduction),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogicCard {
    pub id: String,
    pub title: String,
    pub category: LogicType,
    #[serde(default)]
    pub related_concepts: Vec<String>,
    pub premise: String,
    #[serde(default)]
    pub steps: Vec<String>,
    pub conclusion: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_markdown: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DagEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub target_term: String,
    pub is_red_link: bool,
    pub in_cycle: bool,
}

pub type DagEdgeInfo = DagEdge;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DagNodeStatus {
    Active,
    Anchor,
    Redlink,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DagNode {
    pub id: String,
    pub title: String,
    pub is_red_link: bool,
    pub status: DagNodeStatus,
    pub depth: usize,
    pub dependencies: Vec<String>,
    pub dependents: Vec<String>,
    pub in_cycle: bool,
    pub citation_count: usize,
}

pub type DagNodeInfo = DagNode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedLinkConceptRef {
    pub id: String,
    pub title: String,
    pub in_definition: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedLinkLogicRef {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedLinkEntry {
    pub term: String,
    pub node_id: String,
    pub citation_count: usize,
    pub cited_by_concepts: Vec<RedLinkConceptRef>,
    pub cited_by_logic: Vec<RedLinkLogicRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleInfo {
    pub node_ids: Vec<String>,
    pub titles: Vec<String>,
    pub path_display: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DagReport {
    pub nodes: BTreeMap<String, DagNode>,
    pub edges: Vec<DagEdge>,
    pub cycles: Vec<CycleInfo>,
    pub cyclic_node_ids: BTreeSet<String>,
    pub cyclic_edge_ids: BTreeSet<String>,
    pub red_links: Vec<RedLinkEntry>,
    pub max_depth: usize,
    pub depth_distribution: BTreeMap<usize, usize>,
    pub term_to_node_id: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidationSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardType {
    Concept,
    Logic,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationIssue {
    pub id: String,
    pub card_type: CardType,
    pub card_id: String,
    pub card_title: String,
    pub severity: ValidationSeverity,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub issues: Vec<ValidationIssue>,
    pub by_card_id: BTreeMap<String, Vec<ValidationIssue>>,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub can_submit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JsonlSourceType {
    ConceptQa,
    RecursiveDialogue,
    LogicReasoning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonlMetadata {
    pub source_type: JsonlSourceType,
    pub card_id: String,
    pub card_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsonlTrainingSample {
    pub messages: Vec<ChatMessage>,
    pub metadata: JsonlMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportStats {
    pub total_concepts: usize,
    pub valid_concepts: usize,
    pub anchor_count: usize,
    pub max_depth: usize,
    pub red_link_count: usize,
    pub total_logic_cards: usize,
    pub valid_logic_cards: usize,
    pub total_dialogue_turns: usize,
    pub qa_samples: usize,
    pub dialogue_samples: usize,
    pub logic_samples: usize,
    pub merged_samples: usize,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDatasetBundle {
    pub concepts_qa_jsonl: String,
    pub recursive_dialogues_jsonl: String,
    pub logic_reasoning_jsonl: String,
    pub dataset_merged_jsonl: String,
    pub stats: ExportStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GitPlatform {
    #[default]
    GitHub,
    Gitee,
}

impl GitPlatform {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Gitee => "Gitee",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoConfig {
    pub platform: GitPlatform,
    pub owner: String,
    pub repo: String,
    pub base_branch: String,
    pub concepts_dir: String,
    pub logic_dir: String,
    pub oauth_client_id: String,
    #[serde(default)]
    pub oauth_client_secret: String,
    pub token: String,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth_base_url: Option<String>,
}

impl Default for RepoConfig {
    fn default() -> Self {
        Self {
            platform: GitPlatform::GitHub,
            owner: String::new(),
            repo: String::new(),
            base_branch: "main".to_string(),
            concepts_dir: "concepts".to_string(),
            logic_dir: "logic".to_string(),
            oauth_client_id: String::new(),
            oauth_client_secret: String::new(),
            token: String::new(),
            username: String::new(),
            api_base_url: None,
            oauth_base_url: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftAction {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftChange {
    pub path: String,
    pub card_type: CardType,
    pub card_id: String,
    pub title: String,
    pub action: DraftAction,
    pub before_content: String,
    pub after_content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Same,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_line: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_line: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepStatus {
    Pending,
    Running,
    Done,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitProgressStep {
    pub key: String,
    pub label: String,
    pub status: StepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContributionStatus {
    Submitted,
    Open,
    Merged,
    Closed,
    ExportedLocal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContributionRecord {
    pub id: String,
    pub timestamp: String,
    pub platform: GitPlatform,
    pub repo_full_name: String,
    pub branch_name: String,
    pub pr_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    pub title: String,
    pub changed_count: usize,
    pub status: ContributionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedCardFile {
    pub id: String,
    pub path: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedCorpusSnapshot {
    pub platform: GitPlatform,
    pub repo_full_name: String,
    pub base_branch: String,
    pub head_sha: Option<String>,
    pub synced_at: String,
    pub concepts: Vec<SyncedCardFile>,
    pub logic: Vec<SyncedCardFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncApplyOutcome {
    pub updated_concepts: usize,
    pub updated_logic: usize,
    pub preserved_dirty_ids: Vec<String>,
    pub removed_clean_ids: Vec<String>,
}
