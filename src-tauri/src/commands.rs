use crate::sanitize::{
    sanitize_card_id, sanitize_dir_path, sanitize_import_filename, sanitize_rel_subdir,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};
use worldtree_core::{
    AuthIdentity, CardType, ConceptCard, ContributionRecord, DagReport, DeviceCodeInfo,
    DeviceTokenPoll, DiffLine, DraftAction, DraftChange, ExportDatasetBundle, GitClientOptions,
    GitHostClient, LogicCard, RepoConfig, SubmitProgressStep, SyncApplyOutcome, ValidationReport,
    WorkspaceStore, build_export_datasets, load_corpus_from_dir, parse_concept_markdown,
    parse_logic_markdown, slugify_term, slugify_term_with_prefix, write_export_bundle,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveWorkspaceConfig {
    workspace_dir: String,
}

pub struct AppStateCore {
    pub store: Mutex<WorkspaceStore>,
    pub git_client: GitHostClient,
    pub app_data_dir: PathBuf,
    pub default_export_dir: PathBuf,
    pub active_workspace_file: PathBuf,
    pub workspace_epoch: AtomicU64,
}

pub struct AppState(pub Arc<AppStateCore>);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatePayload {
    pub workspace_dir: String,
    pub default_export_dir: String,
    pub concepts: Vec<ConceptCard>,
    pub logic_cards: Vec<LogicCard>,
    pub baseline_concepts: BTreeMap<String, String>,
    pub baseline_logic: BTreeMap<String, String>,
    pub repo_config: RepoConfig,
    pub contributions: Vec<ContributionRecord>,
    pub last_synced_at: Option<String>,
    pub dag_report: DagReport,
    pub validation_report: ValidationReport,
    pub draft_changes: Vec<DraftChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimRedlinkResult {
    pub card: ConceptCard,
    pub state: WorkspaceStatePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedMarkdownFile {
    pub kind: CardType,
    pub filename: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub imported_concepts: usize,
    pub imported_logic: usize,
    pub state: WorkspaceStatePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDirOutcome {
    pub target_dir: String,
    pub concepts_count: usize,
    pub logic_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportJsonlOutcome {
    pub out_dir: String,
    pub bundle: ExportDatasetBundle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResponse {
    pub outcome: SyncApplyOutcome,
    pub state: WorkspaceStatePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitPrOutcome {
    pub record: ContributionRecord,
    pub state: WorkspaceStatePayload,
}

impl AppStateCore {
    pub fn open(app_data_dir: PathBuf, default_export_dir: PathBuf) -> Result<Self, String> {
        Self::open_with_options(app_data_dir, default_export_dir, GitClientOptions::default())
    }

    pub fn open_with_options(
        app_data_dir: PathBuf,
        default_export_dir: PathBuf,
        git_options: GitClientOptions,
    ) -> Result<Self, String> {
        fs::create_dir_all(&app_data_dir)
            .map_err(|e| format!("初始化应用沙盒目录失败：{e}"))?;

        let active_workspace_file = app_data_dir.join("active_workspace.json");
        let default_workspace_dir = app_data_dir.join("workspace");

        let workspace_dir = if active_workspace_file.is_file() {
            match fs::read_to_string(&active_workspace_file)
                .ok()
                .and_then(|raw| serde_json::from_str::<ActiveWorkspaceConfig>(&raw).ok())
                .and_then(|cfg| sanitize_dir_path(&cfg.workspace_dir).ok())
            {
                Some(path) => path,
                None => default_workspace_dir,
            }
        } else {
            default_workspace_dir
        };

        let store = WorkspaceStore::open(&workspace_dir, None).map_err(|e| e.to_string())?;
        let git_client = GitHostClient::with_options(git_options).map_err(|e| e.to_string())?;

        Ok(Self {
            store: Mutex::new(store),
            git_client,
            app_data_dir,
            default_export_dir,
            active_workspace_file,
            workspace_epoch: AtomicU64::new(0),
        })
    }

    fn build_payload(&self, store: &WorkspaceStore) -> WorkspaceStatePayload {
        let draft_changes = store.compute_draft_changes();
        let mut baseline_concepts = BTreeMap::new();
        for c in store.concepts() {
            if let Some(md) = store.baseline_concept_markdown(&c.id) {
                baseline_concepts.insert(c.id.clone(), md.to_string());
            }
        }
        for ch in &draft_changes {
            if ch.card_type == CardType::Concept && ch.action == DraftAction::Deleted {
                if let Some(md) = store.baseline_concept_markdown(&ch.card_id) {
                    baseline_concepts.insert(ch.card_id.clone(), md.to_string());
                } else {
                    baseline_concepts.insert(ch.card_id.clone(), ch.before_content.clone());
                }
            }
        }

        let mut baseline_logic = BTreeMap::new();
        for l in store.logic_cards() {
            if let Some(md) = store.baseline_logic_markdown(&l.id) {
                baseline_logic.insert(l.id.clone(), md.to_string());
            }
        }
        for ch in &draft_changes {
            if ch.card_type == CardType::Logic && ch.action == DraftAction::Deleted {
                if let Some(md) = store.baseline_logic_markdown(&ch.card_id) {
                    baseline_logic.insert(ch.card_id.clone(), md.to_string());
                } else {
                    baseline_logic.insert(ch.card_id.clone(), ch.before_content.clone());
                }
            }
        }

        let dag_report = store.dag_report();
        let validation_report = store.validation_report();

        WorkspaceStatePayload {
            workspace_dir: store.root_dir().to_string_lossy().to_string(),
            default_export_dir: self.default_export_dir.to_string_lossy().to_string(),
            concepts: store.concepts().to_vec(),
            logic_cards: store.logic_cards().to_vec(),
            baseline_concepts,
            baseline_logic,
            repo_config: store.repo_config().clone(),
            contributions: store.contributions().to_vec(),
            last_synced_at: store.last_synced_at().map(ToString::to_string),
            dag_report,
            validation_report,
            draft_changes,
        }
    }
}

pub fn load_workspace_state_impl(state: &AppStateCore) -> Result<WorkspaceStatePayload, String> {
    let guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn set_workspace_dir_impl(
    state: &AppStateCore,
    dir: String,
) -> Result<WorkspaceStatePayload, String> {
    let clean_dir = sanitize_dir_path(&dir)?;
    let new_store = WorkspaceStore::open(&clean_dir, None).map_err(|e| e.to_string())?;
    let active_cfg = ActiveWorkspaceConfig {
        workspace_dir: clean_dir.to_string_lossy().to_string(),
    };
    if let Some(parent) = state.active_workspace_file.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let json = serde_json::to_string_pretty(&active_cfg)
        .map_err(|e| format!("序列化工作区配置失败：{e}"))?;
    fs::write(&state.active_workspace_file, json)
        .map_err(|e| format!("保存工作区配置失败：{e}"))?;

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    state.workspace_epoch.fetch_add(1, Ordering::SeqCst);
    *guard = new_store;
    Ok(state.build_payload(&guard))
}

pub fn save_concept_card_impl(
    state: &AppStateCore,
    original_id: Option<String>,
    mut card: ConceptCard,
) -> Result<WorkspaceStatePayload, String> {
    let clean_orig = match original_id {
        Some(ref orig) if !orig.trim().is_empty() => Some(sanitize_card_id(orig)?),
        Some(_) => return Err("原概念 ID 不能为空字符串。".to_string()),
        None => None,
    };

    if card.id.trim().is_empty() {
        card.id = slugify_term(&card.title);
    }
    card.id = sanitize_card_id(&card.id)?;

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    if clean_orig.as_deref() != Some(card.id.as_str())
        && guard.concepts().iter().any(|c| c.id == card.id)
    {
        return Err(format!(
            "已存在 ID 为「{}」的概念卡片，请改用其他 ID。",
            card.id
        ));
    }
    guard
        .save_concept(clean_orig.as_deref(), card)
        .map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn save_logic_card_impl(
    state: &AppStateCore,
    original_id: Option<String>,
    mut card: LogicCard,
) -> Result<WorkspaceStatePayload, String> {
    let clean_orig = match original_id {
        Some(ref orig) if !orig.trim().is_empty() => Some(sanitize_card_id(orig)?),
        Some(_) => return Err("原逻辑卡片 ID 不能为空字符串。".to_string()),
        None => None,
    };

    if card.id.trim().is_empty() {
        card.id = slugify_term_with_prefix(&card.title, "logic");
    }
    card.id = sanitize_card_id(&card.id)?;

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    if clean_orig.as_deref() != Some(card.id.as_str())
        && guard.logic_cards().iter().any(|l| l.id == card.id)
    {
        return Err(format!(
            "已存在 ID 为「{}」的逻辑推理卡片，请改用其他 ID。",
            card.id
        ));
    }
    guard
        .save_logic(clean_orig.as_deref(), card)
        .map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn delete_concept_card_impl(
    state: &AppStateCore,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    let clean_id = sanitize_card_id(&id)?;
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    guard.delete_concept(&clean_id).map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn delete_logic_card_impl(
    state: &AppStateCore,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    let clean_id = sanitize_card_id(&id)?;
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    guard.delete_logic(&clean_id).map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn claim_redlink_impl(
    state: &AppStateCore,
    term: String,
) -> Result<ClaimRedlinkResult, String> {
    let clean_term = term.trim();
    if clean_term.is_empty() {
        return Err("待认领红链词条不能为空。".to_string());
    }
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    let card = guard.claim_redlink(clean_term).map_err(|e| e.to_string())?;
    let payload = state.build_payload(&guard);
    Ok(ClaimRedlinkResult {
        card,
        state: payload,
    })
}

pub fn diff_card_draft_impl(
    state: &AppStateCore,
    card_type: CardType,
    id: String,
) -> Result<Vec<DiffLine>, String> {
    let clean_id = sanitize_card_id(&id)?;
    let guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    let diff = match card_type {
        CardType::Concept => guard.diff_concept_draft(&clean_id),
        CardType::Logic => guard.diff_logic_draft(&clean_id),
    };
    Ok(diff.unwrap_or_default())
}

pub fn revert_draft_impl(
    state: &AppStateCore,
    card_type: CardType,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    let clean_id = sanitize_card_id(&id)?;
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    match card_type {
        CardType::Concept => guard
            .revert_concept_draft(&clean_id)
            .map_err(|e| e.to_string())?,
        CardType::Logic => guard
            .revert_logic_draft(&clean_id)
            .map_err(|e| e.to_string())?,
    }
    Ok(state.build_payload(&guard))
}

pub fn revert_all_drafts_impl(state: &AppStateCore) -> Result<WorkspaceStatePayload, String> {
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    guard.revert_all_drafts().map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn reset_to_seed_impl(state: &AppStateCore) -> Result<WorkspaceStatePayload, String> {
    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    guard.reset_to_seed().map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub fn import_corpus_dir_impl(
    state: &AppStateCore,
    source_dir: String,
) -> Result<ImportOutcome, String> {
    let clean_dir = sanitize_dir_path(&source_dir)?;
    let (concepts, logic_cards) = load_corpus_from_dir(&clean_dir).map_err(|e| e.to_string())?;

    let mut sanitized_concepts = Vec::with_capacity(concepts.len());
    for mut c in concepts {
        if c.id.trim().is_empty() {
            c.id = slugify_term(&c.title);
        }
        c.id = sanitize_card_id(&c.id)?;
        sanitized_concepts.push(c);
    }

    let mut sanitized_logic = Vec::with_capacity(logic_cards.len());
    for mut l in logic_cards {
        if l.id.trim().is_empty() {
            l.id = slugify_term_with_prefix(&l.title, "logic");
        }
        l.id = sanitize_card_id(&l.id)?;
        sanitized_logic.push(l);
    }

    let imported_concepts = sanitized_concepts.len();
    let imported_logic = sanitized_logic.len();

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    for c in sanitized_concepts {
        guard.save_concept(None, c).map_err(|e| e.to_string())?;
    }
    for l in sanitized_logic {
        guard.save_logic(None, l).map_err(|e| e.to_string())?;
    }

    let payload = state.build_payload(&guard);
    Ok(ImportOutcome {
        imported_concepts,
        imported_logic,
        state: payload,
    })
}

pub fn import_markdown_files_impl(
    state: &AppStateCore,
    files: Vec<ImportedMarkdownFile>,
) -> Result<ImportOutcome, String> {
    if files.is_empty() {
        return Err("请至少选择 1 个 Markdown 文件进行导入。".to_string());
    }

    let mut concepts_to_save = Vec::new();
    let mut logic_to_save = Vec::new();

    for file in files {
        let stem = sanitize_import_filename(&file.filename)?;
        match file.kind {
            CardType::Concept => {
                let mut card = parse_concept_markdown(&file.content, Some(&stem))
                    .map_err(|e| e.to_string())?;
                if card.id.trim().is_empty() {
                    card.id = stem;
                }
                card.id = sanitize_card_id(&card.id)?;
                concepts_to_save.push(card);
            }
            CardType::Logic => {
                let mut card =
                    parse_logic_markdown(&file.content, Some(&stem)).map_err(|e| e.to_string())?;
                if card.id.trim().is_empty() {
                    card.id = stem;
                }
                card.id = sanitize_card_id(&card.id)?;
                logic_to_save.push(card);
            }
        }
    }

    let imported_concepts = concepts_to_save.len();
    let imported_logic = logic_to_save.len();

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    for c in concepts_to_save {
        guard.save_concept(None, c).map_err(|e| e.to_string())?;
    }
    for l in logic_to_save {
        guard.save_logic(None, l).map_err(|e| e.to_string())?;
    }

    let payload = state.build_payload(&guard);
    Ok(ImportOutcome {
        imported_concepts,
        imported_logic,
        state: payload,
    })
}

pub fn export_corpus_dir_impl(
    state: &AppStateCore,
    target_dir: Option<String>,
) -> Result<ExportDirOutcome, String> {
    let dir = match target_dir {
        Some(raw) if !raw.trim().is_empty() => sanitize_dir_path(&raw)?,
        _ => state.default_export_dir.join("corpus"),
    };

    let guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    let (concepts_count, logic_count) = guard.export_corpus_dir(&dir).map_err(|e| e.to_string())?;
    Ok(ExportDirOutcome {
        target_dir: dir.to_string_lossy().to_string(),
        concepts_count,
        logic_count,
    })
}

pub fn export_jsonl_bundle_impl(
    state: &AppStateCore,
    out_dir: Option<String>,
    write_to_disk: Option<bool>,
) -> Result<ExportJsonlOutcome, String> {
    let out_path = match out_dir {
        Some(raw) if !raw.trim().is_empty() => sanitize_dir_path(&raw)?,
        _ => state.default_export_dir.join("jsonl"),
    };

    let (concepts, logic_cards, dag, validation) = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        (
            guard.concepts().to_vec(),
            guard.logic_cards().to_vec(),
            guard.dag_report(),
            guard.validation_report(),
        )
    };

    let bundle = build_export_datasets(&concepts, &logic_cards, &dag, &validation);
    if write_to_disk.unwrap_or(true) {
        write_export_bundle(&bundle, &out_path).map_err(|e| e.to_string())?;
    }

    Ok(ExportJsonlOutcome {
        out_dir: out_path.to_string_lossy().to_string(),
        bundle,
    })
}

pub fn save_repo_config_impl(
    state: &AppStateCore,
    mut config: RepoConfig,
) -> Result<WorkspaceStatePayload, String> {
    config.concepts_dir = sanitize_rel_subdir(&config.concepts_dir)?;
    config.logic_dir = sanitize_rel_subdir(&config.logic_dir)?;

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    guard.update_repo_config(config).map_err(|e| e.to_string())?;
    Ok(state.build_payload(&guard))
}

pub async fn sync_upstream_corpus_impl(
    state: &AppStateCore,
    overwrite_dirty: Option<bool>,
) -> Result<SyncResponse, String> {
    let (start_epoch, start_root, cfg) = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        (
            state.workspace_epoch.load(Ordering::SeqCst),
            guard.root_dir().to_path_buf(),
            guard.repo_config().clone(),
        )
    };

    let snapshot = state
        .git_client
        .sync_upstream_corpus(&cfg)
        .await
        .map_err(|e| e.to_string())?;

    for f in &snapshot.concepts {
        let card = parse_concept_markdown(&f.content, Some(&f.id)).map_err(|e| e.to_string())?;
        sanitize_card_id(&card.id)?;
    }
    for f in &snapshot.logic {
        let card = parse_logic_markdown(&f.content, Some(&f.id)).map_err(|e| e.to_string())?;
        sanitize_card_id(&card.id)?;
    }

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    if state.workspace_epoch.load(Ordering::SeqCst) != start_epoch
        || guard.root_dir() != start_root.as_path()
    {
        return Err("工作区已切换，已取消应用旧工作区的上游同步快照。".to_string());
    }
    let outcome = guard
        .apply_synced_snapshot(snapshot, overwrite_dirty.unwrap_or(false))
        .map_err(|e| e.to_string())?;
    let payload = state.build_payload(&guard);
    Ok(SyncResponse {
        outcome,
        state: payload,
    })
}

pub async fn github_device_code_start_impl(
    state: &AppStateCore,
    client_id: Option<String>,
) -> Result<DeviceCodeInfo, String> {
    let mut cfg = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        guard.repo_config().clone()
    };

    if let Some(cid) = client_id {
        let trimmed = cid.trim();
        if !trimmed.is_empty() {
            cfg.oauth_client_id = trimmed.to_string();
        }
    }

    state
        .git_client
        .request_github_device_code(&cfg)
        .await
        .map_err(|e| e.to_string())
}

pub async fn github_device_code_poll_impl(
    state: &AppStateCore,
    device_code: String,
    client_id: Option<String>,
) -> Result<DeviceTokenPoll, String> {
    let mut cfg = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        guard.repo_config().clone()
    };

    if let Some(cid) = client_id {
        let trimmed = cid.trim();
        if !trimmed.is_empty() {
            cfg.oauth_client_id = trimmed.to_string();
        }
    }

    let poll = state
        .git_client
        .poll_github_device_token(&cfg, &device_code)
        .await
        .map_err(|e| e.to_string())?;

    if let DeviceTokenPoll::Authorized {
        ref access_token,
        ref username,
    } = poll
    {
        let mut guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        let mut next_cfg = guard.repo_config().clone();
        next_cfg.token = access_token.clone();
        next_cfg.username = username.clone();
        guard
            .update_repo_config(next_cfg)
            .map_err(|e| e.to_string())?;
    }

    Ok(poll)
}

pub fn gitee_oauth_authorize_url_impl(
    state: &AppStateCore,
    redirect_uri: String,
    state_param: String,
) -> Result<String, String> {
    let cfg = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        guard.repo_config().clone()
    };
    GitHostClient::gitee_oauth_authorize_url(&cfg, &redirect_uri, &state_param)
        .map_err(|e| e.to_string())
}

pub async fn exchange_gitee_oauth_code_impl(
    state: &AppStateCore,
    code: String,
    redirect_uri: String,
) -> Result<AuthIdentity, String> {
    let cfg = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        guard.repo_config().clone()
    };

    let identity = state
        .git_client
        .exchange_gitee_oauth_code(&cfg, &code, &redirect_uri)
        .await
        .map_err(|e| e.to_string())?;

    {
        let mut guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        let mut next_cfg = guard.repo_config().clone();
        next_cfg.token = identity.access_token.clone();
        next_cfg.username = identity.username.clone();
        guard
            .update_repo_config(next_cfg)
            .map_err(|e| e.to_string())?;
    }

    Ok(identity)
}

pub async fn submit_pr_impl<F>(
    state: &AppStateCore,
    token_override: Option<String>,
    mut on_progress: F,
) -> Result<SubmitPrOutcome, String>
where
    F: FnMut(&[SubmitProgressStep]),
{
    let (start_epoch, start_root, cfg, changes, dag, validation) = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        (
            state.workspace_epoch.load(Ordering::SeqCst),
            guard.root_dir().to_path_buf(),
            guard.repo_config().clone(),
            guard.compute_draft_changes(),
            guard.dag_report(),
            guard.validation_report(),
        )
    };

    let token = token_override.unwrap_or_default();
    let record = state
        .git_client
        .submit_contribution_pr(&cfg, &token, &changes, &dag, &validation, |steps| {
            on_progress(steps);
        })
        .await
        .map_err(|e| e.to_string())?;

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    if state.workspace_epoch.load(Ordering::SeqCst) != start_epoch
        || guard.root_dir() != start_root.as_path()
    {
        let mut orig_store =
            WorkspaceStore::open(&start_root, None).map_err(|e| e.to_string())?;
        orig_store
            .mark_changes_committed(record.clone(), &changes)
            .map_err(|e| e.to_string())?;
        let payload = state.build_payload(&guard);
        return Ok(SubmitPrOutcome {
            record,
            state: payload,
        });
    }

    guard
        .mark_changes_committed(record.clone(), &changes)
        .map_err(|e| e.to_string())?;
    let payload = state.build_payload(&guard);
    Ok(SubmitPrOutcome {
        record,
        state: payload,
    })
}

pub async fn refresh_contribution_statuses_impl(
    state: &AppStateCore,
) -> Result<WorkspaceStatePayload, String> {
    let (start_epoch, start_root, cfg, pr_numbers) = {
        let guard = state
            .store
            .lock()
            .map_err(|_| "工作区状态锁异常。".to_string())?;
        let mut seen = HashSet::new();
        let mut nums = Vec::new();
        for c in guard.contributions() {
            if let Some(num) = c.pr_number
                && seen.insert(num)
            {
                nums.push(num);
            }
        }
        (
            state.workspace_epoch.load(Ordering::SeqCst),
            guard.root_dir().to_path_buf(),
            guard.repo_config().clone(),
            nums,
        )
    };

    let mut updated_records = Vec::new();
    for pr_num in pr_numbers {
        let rec = state
            .git_client
            .fetch_pr_status(&cfg, &cfg.token, pr_num)
            .await
            .map_err(|e| e.to_string())?;
        updated_records.push(rec);
    }

    let mut guard = state
        .store
        .lock()
        .map_err(|_| "工作区状态锁异常。".to_string())?;
    if state.workspace_epoch.load(Ordering::SeqCst) != start_epoch
        || guard.root_dir() != start_root.as_path()
    {
        return Ok(state.build_payload(&guard));
    }
    for rec in updated_records {
        guard
            .update_contribution_record(rec)
            .map_err(|e| e.to_string())?;
    }
    Ok(state.build_payload(&guard))
}

#[tauri::command]
pub fn load_workspace_state(state: State<'_, AppState>) -> Result<WorkspaceStatePayload, String> {
    load_workspace_state_impl(&state.0)
}

#[tauri::command]
pub fn set_workspace_dir(
    state: State<'_, AppState>,
    dir: String,
) -> Result<WorkspaceStatePayload, String> {
    set_workspace_dir_impl(&state.0, dir)
}

#[tauri::command]
pub fn save_concept_card(
    state: State<'_, AppState>,
    original_id: Option<String>,
    card: ConceptCard,
) -> Result<WorkspaceStatePayload, String> {
    save_concept_card_impl(&state.0, original_id, card)
}

#[tauri::command]
pub fn save_logic_card(
    state: State<'_, AppState>,
    original_id: Option<String>,
    card: LogicCard,
) -> Result<WorkspaceStatePayload, String> {
    save_logic_card_impl(&state.0, original_id, card)
}

#[tauri::command]
pub fn delete_concept_card(
    state: State<'_, AppState>,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    delete_concept_card_impl(&state.0, id)
}

#[tauri::command]
pub fn delete_logic_card(
    state: State<'_, AppState>,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    delete_logic_card_impl(&state.0, id)
}

#[tauri::command]
pub fn claim_redlink(
    state: State<'_, AppState>,
    term: String,
) -> Result<ClaimRedlinkResult, String> {
    claim_redlink_impl(&state.0, term)
}

#[tauri::command]
pub fn diff_card_draft(
    state: State<'_, AppState>,
    card_type: CardType,
    id: String,
) -> Result<Vec<DiffLine>, String> {
    diff_card_draft_impl(&state.0, card_type, id)
}

#[tauri::command]
pub fn revert_draft(
    state: State<'_, AppState>,
    card_type: CardType,
    id: String,
) -> Result<WorkspaceStatePayload, String> {
    revert_draft_impl(&state.0, card_type, id)
}

#[tauri::command]
pub fn revert_all_drafts(state: State<'_, AppState>) -> Result<WorkspaceStatePayload, String> {
    revert_all_drafts_impl(&state.0)
}

#[tauri::command]
pub fn reset_to_seed(state: State<'_, AppState>) -> Result<WorkspaceStatePayload, String> {
    reset_to_seed_impl(&state.0)
}

#[tauri::command]
pub fn import_corpus_dir(
    state: State<'_, AppState>,
    source_dir: String,
) -> Result<ImportOutcome, String> {
    import_corpus_dir_impl(&state.0, source_dir)
}

#[tauri::command]
pub fn import_markdown_files(
    state: State<'_, AppState>,
    files: Vec<ImportedMarkdownFile>,
) -> Result<ImportOutcome, String> {
    import_markdown_files_impl(&state.0, files)
}

#[tauri::command]
pub fn export_corpus_dir(
    state: State<'_, AppState>,
    target_dir: Option<String>,
) -> Result<ExportDirOutcome, String> {
    export_corpus_dir_impl(&state.0, target_dir)
}

#[tauri::command]
pub fn export_jsonl_bundle(
    state: State<'_, AppState>,
    out_dir: Option<String>,
    write_to_disk: Option<bool>,
) -> Result<ExportJsonlOutcome, String> {
    export_jsonl_bundle_impl(&state.0, out_dir, write_to_disk)
}

#[tauri::command]
pub fn save_repo_config(
    state: State<'_, AppState>,
    config: RepoConfig,
) -> Result<WorkspaceStatePayload, String> {
    save_repo_config_impl(&state.0, config)
}

#[tauri::command]
pub async fn sync_upstream_corpus(
    state: State<'_, AppState>,
    overwrite_dirty: Option<bool>,
) -> Result<SyncResponse, String> {
    sync_upstream_corpus_impl(&state.0, overwrite_dirty).await
}

#[tauri::command]
pub async fn github_device_code_start(
    state: State<'_, AppState>,
    client_id: Option<String>,
) -> Result<DeviceCodeInfo, String> {
    github_device_code_start_impl(&state.0, client_id).await
}

#[tauri::command]
pub async fn github_device_code_poll(
    state: State<'_, AppState>,
    device_code: String,
    client_id: Option<String>,
) -> Result<DeviceTokenPoll, String> {
    github_device_code_poll_impl(&state.0, device_code, client_id).await
}

#[tauri::command]
pub fn gitee_oauth_authorize_url(
    state: State<'_, AppState>,
    redirect_uri: String,
    state_param: String,
) -> Result<String, String> {
    gitee_oauth_authorize_url_impl(&state.0, redirect_uri, state_param)
}

#[tauri::command]
pub async fn exchange_gitee_oauth_code(
    state: State<'_, AppState>,
    code: String,
    redirect_uri: String,
) -> Result<AuthIdentity, String> {
    exchange_gitee_oauth_code_impl(&state.0, code, redirect_uri).await
}

#[tauri::command]
pub async fn submit_pr(
    app: AppHandle,
    state: State<'_, AppState>,
    token_override: Option<String>,
) -> Result<SubmitPrOutcome, String> {
    submit_pr_impl(&state.0, token_override, |steps| {
        let _ = app.emit("submit-progress", steps);
    })
    .await
}

#[tauri::command]
pub async fn refresh_contribution_statuses(
    state: State<'_, AppState>,
) -> Result<WorkspaceStatePayload, String> {
    refresh_contribution_statuses_impl(&state.0).await
}
