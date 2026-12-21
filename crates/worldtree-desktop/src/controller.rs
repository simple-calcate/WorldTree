use crate::autocomplete::{
    BracketTrigger, SuggestionItem, detect_bracket_trigger, query_bracket_suggestions,
};
use crate::config::{
    DesktopConfig, GraphViewMode, LayoutDirection, resolve_config_path, resolve_workspace_dir,
};
use crate::editor_sync::{
    ConceptEditorBuffer, EditorMode, EditorTarget, LogicEditorBuffer, compute_live_preview,
    disambiguate_id,
};
use crate::graph_layout::{GraphLayout, ViewportState, compute_graph_layout};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use worldtree_core::{
    AuthIdentity, CardType, ConceptCard, ContributionRecord, DagReport, DeviceCodeInfo,
    DeviceTokenPoll, DiffLine, DraftChange, ExportDatasetBundle, ExportStats,
    GITEE_NO_DEVICE_FLOW_NOTICE, GitClientOptions, GitHostClient, RepoConfig, Result,
    SubmitProgressStep, SyncApplyOutcome, ValidationReport, ValidationSeverity, WorkspaceStore,
    WorldTreeError, build_export_datasets, serialize_concept_markdown, serialize_logic_markdown,
    validate_corpus, write_export_bundle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Concepts,
    Logic,
}

static TOKIO_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

pub fn shared_tokio_runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(rt) = TOKIO_RUNTIME.get() {
        return Ok(rt);
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("worldtree-tokio")
        .build()
        .map_err(|e| WorldTreeError::GitHost(format!("初始化异步运行时失败：{e}")))?;
    let _ = TOKIO_RUNTIME.set(rt);
    Ok(TOKIO_RUNTIME.get().expect("runtime initialized"))
}

pub struct DesktopAppController {
    pub config_path: PathBuf,
    pub config: DesktopConfig,
    pub store: WorkspaceStore,
    pub store_dag: DagReport,
    pub store_validation: ValidationReport,
    pub preview_dag: DagReport,
    pub preview_validation: ValidationReport,
    pub graph_layout: GraphLayout,
    pub viewport: ViewportState,
    pub focus_id: Option<String>,
    pub editor: EditorTarget,
    pub editor_mode: EditorMode,
    pub sidebar_tab: SidebarTab,
    pub filter_redlinks_only: bool,
    pub filter_drafts_only: bool,
    pub search_query: String,
    pub git_client: Arc<GitHostClient>,
    pub github_device_code: Option<DeviceCodeInfo>,
    pub submit_steps: Vec<SubmitProgressStep>,
    pub last_export_bundle: Option<ExportDatasetBundle>,
    pub last_error: Option<String>,
    pub last_status_message: Option<String>,
}

impl DesktopAppController {
    pub fn open(
        explicit_workspace: Option<&Path>,
        explicit_config: Option<&Path>,
    ) -> Result<Self> {
        let config_path = resolve_config_path(explicit_config);
        let config = DesktopConfig::load_or_default(&config_path)
            .map_err(|e| WorldTreeError::InvalidConfig(e.to_string()))?;
        let workspace_dir = resolve_workspace_dir(explicit_workspace, &config);
        Self::validate_workspace_path(&workspace_dir)?;

        let store = WorkspaceStore::open(&workspace_dir, None)?;
        let git_client = Arc::new(GitHostClient::new()?);
        let store_dag = store.dag_report();
        let store_validation =
            validate_corpus(store.concepts(), store.logic_cards(), &store_dag);

        let initial_focus = Self::pick_initial_focus(&store_dag, store.concepts());
        let initial_editor = initial_focus
            .as_deref()
            .and_then(|id| store.concepts().iter().find(|c| c.id == id).cloned())
            .map(ConceptEditorBuffer::from_card)
            .map(EditorTarget::Concept)
            .unwrap_or(EditorTarget::None);

        let mut controller = Self {
            config_path,
            config,
            store,
            store_dag,
            store_validation,
            preview_dag: DagReport {
                nodes: Default::default(),
                edges: Vec::new(),
                cycles: Vec::new(),
                cyclic_node_ids: Default::default(),
                cyclic_edge_ids: Default::default(),
                red_links: Vec::new(),
                max_depth: 0,
                depth_distribution: Default::default(),
                term_to_node_id: Default::default(),
            },
            preview_validation: ValidationReport {
                issues: Vec::new(),
                by_card_id: Default::default(),
                error_count: 0,
                warning_count: 0,
                info_count: 0,
                can_submit: true,
            },
            graph_layout: GraphLayout::default(),
            viewport: ViewportState::default(),
            focus_id: initial_focus,
            editor: initial_editor,
            editor_mode: EditorMode::Form,
            sidebar_tab: SidebarTab::Concepts,
            filter_redlinks_only: false,
            filter_drafts_only: false,
            search_query: String::new(),
            git_client,
            github_device_code: None,
            submit_steps: Vec::new(),
            last_export_bundle: None,
            last_error: None,
            last_status_message: None,
        };
        controller.recompute();
        Ok(controller)
    }

    pub fn switch_workspace(&mut self, new_dir: impl AsRef<Path>) -> Result<()> {
        let new_dir = new_dir.as_ref();
        Self::validate_workspace_path(new_dir)?;
        let new_store = WorkspaceStore::open(new_dir, None)?;

        let mut next_config = self.config.clone();
        next_config.record_recent_workspace(new_dir);
        next_config
            .save(&self.config_path)
            .map_err(|e| WorldTreeError::InvalidConfig(e.to_string()))?;

        self.store = new_store;
        self.config = next_config;

        self.github_device_code = None;
        self.submit_steps.clear();
        self.last_export_bundle = None;
        self.last_error = None;
        self.viewport.reset();

        let store_dag = self.store.dag_report();
        let initial_focus = Self::pick_initial_focus(&store_dag, self.store.concepts());
        self.focus_id = initial_focus.clone();
        self.editor = initial_focus
            .as_deref()
            .and_then(|id| self.store.concepts().iter().find(|c| c.id == id).cloned())
            .map(ConceptEditorBuffer::from_card)
            .map(EditorTarget::Concept)
            .unwrap_or(EditorTarget::None);
        self.editor_mode = EditorMode::Form;
        self.recompute();
        self.last_status_message = Some(format!("已切换工作区至：{}", new_dir.display()));
        Ok(())
    }

    pub fn recompute(&mut self) {
        self.store_dag = self.store.dag_report();
        self.store_validation = validate_corpus(
            self.store.concepts(),
            self.store.logic_cards(),
            &self.store_dag,
        );
        let (preview_dag, preview_validation) = compute_live_preview(
            self.store.concepts(),
            self.store.logic_cards(),
            &self.editor,
        );
        self.preview_dag = preview_dag;
        self.preview_validation = preview_validation;

        if let Some(fid) = &self.focus_id
            && !self.preview_dag.nodes.contains_key(fid)
        {
            self.focus_id = Self::pick_initial_focus(&self.preview_dag, self.store.concepts());
        } else if self.focus_id.is_none() {
            self.focus_id = Self::pick_initial_focus(&self.preview_dag, self.store.concepts());
        }

        self.graph_layout = compute_graph_layout(
            &self.preview_dag,
            self.config.graph_view_mode,
            self.focus_id.as_deref(),
            self.config.subtree_hops,
            self.config.layout_direction,
        );
    }

    pub fn select_concept(&mut self, id: &str) {
        if let Some(card) = self.store.concepts().iter().find(|c| c.id == id).cloned() {
            self.focus_id = Some(card.id.clone());
            self.editor = EditorTarget::Concept(ConceptEditorBuffer::from_card(card));
            self.sidebar_tab = SidebarTab::Concepts;
            self.last_error = None;
            self.recompute();
        }
    }

    pub fn select_logic(&mut self, id: &str) {
        if let Some(card) = self.store.logic_cards().iter().find(|c| c.id == id).cloned() {
            self.editor = EditorTarget::Logic(LogicEditorBuffer::from_card(card));
            self.sidebar_tab = SidebarTab::Logic;
            self.last_error = None;
            self.recompute();
        }
    }

    pub fn new_concept(&mut self, title: &str) {
        let buf = ConceptEditorBuffer::new_blank_with_existing_ids(
            title,
            self.store.concepts().iter().map(|c| c.id.as_str()),
        );
        self.focus_id = Some(buf.card.id.clone());
        self.editor = EditorTarget::Concept(buf);
        self.editor_mode = EditorMode::Form;
        self.sidebar_tab = SidebarTab::Concepts;
        self.last_error = None;
        self.recompute();
    }

    pub fn new_logic(&mut self, title: &str) {
        let buf = LogicEditorBuffer::new_blank_with_existing_ids(
            title,
            self.store.logic_cards().iter().map(|l| l.id.as_str()),
        );
        self.editor = EditorTarget::Logic(buf);
        self.editor_mode = EditorMode::Form;
        self.sidebar_tab = SidebarTab::Logic;
        self.last_error = None;
        self.recompute();
    }

    pub fn claim_redlink_and_focus(&mut self, term: &str) -> Result<ConceptCard> {
        let clean = term.trim();
        if clean.is_empty() {
            return Err(WorldTreeError::ValidationBlocked(
                "红链词条名称不能为空。".to_string(),
            ));
        }
        let card = self.store.claim_redlink(clean)?;
        self.focus_id = Some(card.id.clone());
        self.editor = EditorTarget::Concept(ConceptEditorBuffer::from_card(card.clone()));
        self.editor_mode = EditorMode::Form;
        self.sidebar_tab = SidebarTab::Concepts;
        if self.config.graph_view_mode == GraphViewMode::RedLinkPool {
            self.config.graph_view_mode = GraphViewMode::Subtree;
            let _ = self.config.save(&self.config_path);
        }
        self.last_error = None;
        self.last_status_message = Some(format!("已认领红链词条「{}」，可开始补全定义。", card.title));
        self.recompute();
        Ok(card)
    }

    pub fn set_editor_mode(&mut self, mode: EditorMode) {
        self.editor_mode = mode;
    }

    pub fn update_concept_form<F>(&mut self, f: F)
    where
        F: FnOnce(&mut ConceptEditorBuffer),
    {
        if let EditorTarget::Concept(buf) = &mut self.editor {
            let prev_id = buf.card.id.clone();
            let focus_tracked = self.focus_id.as_deref() == Some(prev_id.as_str());
            f(buf);
            let unique_id = disambiguate_id(
                &buf.card.id,
                self.store.concepts().iter().map(|c| c.id.as_str()),
                buf.original_id.as_deref(),
            );
            if unique_id != buf.card.id {
                buf.card.id = unique_id;
                buf.sync_from_form();
            }
            if focus_tracked {
                self.focus_id = Some(buf.card.id.clone());
            }
            self.recompute();
        }
    }

    pub fn update_logic_form<F>(&mut self, f: F)
    where
        F: FnOnce(&mut LogicEditorBuffer),
    {
        if let EditorTarget::Logic(buf) = &mut self.editor {
            f(buf);
            let unique_id = disambiguate_id(
                &buf.card.id,
                self.store.logic_cards().iter().map(|l| l.id.as_str()),
                buf.original_id.as_deref(),
            );
            if unique_id != buf.card.id {
                buf.card.id = unique_id;
                buf.sync_from_form();
            }
            self.recompute();
        }
    }

    pub fn update_editor_markdown(&mut self, raw_md: &str) -> std::result::Result<(), String> {
        let prev_concept_id = match &self.editor {
            EditorTarget::Concept(buf) => Some(buf.card.id.clone()),
            _ => None,
        };
        let res = match &mut self.editor {
            EditorTarget::Concept(buf) => buf.sync_from_markdown(raw_md),
            EditorTarget::Logic(buf) => buf.sync_from_markdown(raw_md),
            EditorTarget::None => Err("当前未选中任何卡片。".to_string()),
        };
        if res.is_ok() {
            match &mut self.editor {
                EditorTarget::Concept(buf) => {
                    let unique_id = disambiguate_id(
                        &buf.card.id,
                        self.store.concepts().iter().map(|c| c.id.as_str()),
                        buf.original_id.as_deref(),
                    );
                    if unique_id != buf.card.id {
                        buf.card.id = unique_id;
                    }
                    if let Some(prev) = &prev_concept_id
                        && self.focus_id.as_deref() == Some(prev.as_str())
                    {
                        self.focus_id = Some(buf.card.id.clone());
                    }
                }
                EditorTarget::Logic(buf) => {
                    let unique_id = disambiguate_id(
                        &buf.card.id,
                        self.store.logic_cards().iter().map(|l| l.id.as_str()),
                        buf.original_id.as_deref(),
                    );
                    if unique_id != buf.card.id {
                        buf.card.id = unique_id;
                    }
                }
                EditorTarget::None => {}
            }
            self.recompute();
        }
        res
    }

    pub fn save_active_draft(&mut self) -> Result<()> {
        match &mut self.editor {
            EditorTarget::None => Err(WorldTreeError::ValidationBlocked(
                "当前没有正在编辑的卡片。".to_string(),
            )),
            EditorTarget::Concept(buf) => {
                if let Some(err) = &buf.parse_error {
                    return Err(WorldTreeError::Parse(err.clone()));
                }
                if buf.card.title.trim().is_empty() {
                    return Err(WorldTreeError::ValidationBlocked(
                        "保存草稿前请填写概念名称（title）。".to_string(),
                    ));
                }
                let orig = buf.original_id.clone();
                let mut card = buf.card.clone();
                if card.id.trim().is_empty() {
                    card.id = worldtree_core::slugify_term(&card.title);
                }
                card.id = disambiguate_id(
                    &card.id,
                    self.store.concepts().iter().map(|c| c.id.as_str()),
                    orig.as_deref(),
                );
                self.store.save_concept(orig.as_deref(), card.clone())?;
                buf.original_id = Some(card.id.clone());
                buf.card = card.clone();
                buf.markdown_source = serialize_concept_markdown(&card);
                buf.dirty = false;
                self.focus_id = Some(card.id.clone());
                self.recompute();
                self.last_status_message = Some(format!("已保存概念草稿「{}」。", card.title));
                Ok(())
            }
            EditorTarget::Logic(buf) => {
                if let Some(err) = &buf.parse_error {
                    return Err(WorldTreeError::Parse(err.clone()));
                }
                if buf.card.title.trim().is_empty() {
                    return Err(WorldTreeError::ValidationBlocked(
                        "保存草稿前请填写逻辑卡片标题（title）。".to_string(),
                    ));
                }
                let orig = buf.original_id.clone();
                let mut card = buf.card.clone();
                if card.id.trim().is_empty() {
                    card.id = worldtree_core::slugify_term_with_prefix(&card.title, "logic");
                }
                card.id = disambiguate_id(
                    &card.id,
                    self.store.logic_cards().iter().map(|l| l.id.as_str()),
                    orig.as_deref(),
                );
                self.store.save_logic(orig.as_deref(), card.clone())?;
                buf.original_id = Some(card.id.clone());
                buf.card = card.clone();
                buf.markdown_source = serialize_logic_markdown(&card);
                buf.dirty = false;
                self.recompute();
                self.last_status_message = Some(format!("已保存逻辑草稿「{}」。", card.title));
                Ok(())
            }
        }
    }

    pub fn submit_active_card_check(&mut self) -> Result<()> {
        if !self.preview_dag.cycles.is_empty() {
            let paths = self
                .preview_dag
                .cycles
                .iter()
                .map(|c| c.path_display.as_str())
                .collect::<Vec<_>>()
                .join("；");
            return Err(WorldTreeError::ValidationBlocked(format!(
                "检测到循环依赖闭环，已阻止提交：{paths}"
            )));
        }
        if let Some(first_err) = self
            .preview_validation
            .issues
            .iter()
            .find(|i| i.severity == ValidationSeverity::Error)
        {
            return Err(WorldTreeError::ValidationBlocked(format!(
                "卡片「{}」存在阻断校验错误：{}",
                first_err.card_title, first_err.message
            )));
        }
        self.save_active_draft()
    }

    pub fn draft_changes(&self) -> Vec<DraftChange> {
        self.store.compute_draft_changes()
    }

    pub fn active_diff(&self) -> Option<Vec<DiffLine>> {
        match &self.editor {
            EditorTarget::Concept(buf) => self.store.diff_concept_draft(&buf.card.id),
            EditorTarget::Logic(buf) => self.store.diff_logic_draft(&buf.card.id),
            EditorTarget::None => None,
        }
    }

    pub fn active_diff_texts(&self) -> Option<(String, String, String)> {
        match &self.editor {
            EditorTarget::Concept(buf) => {
                let id = buf.original_id.as_deref().unwrap_or(buf.card.id.as_str());
                let before = self
                    .store
                    .baseline_concept_markdown(id)
                    .unwrap_or("")
                    .to_string();
                let after = buf.markdown_source.clone();
                let path = format!("{}/{}.md", self.store.repo_config().concepts_dir, buf.card.id);
                Some((path, before, after))
            }
            EditorTarget::Logic(buf) => {
                let id = buf.original_id.as_deref().unwrap_or(buf.card.id.as_str());
                let before = self
                    .store
                    .baseline_logic_markdown(id)
                    .unwrap_or("")
                    .to_string();
                let after = buf.markdown_source.clone();
                let path = format!("{}/{}.md", self.store.repo_config().logic_dir, buf.card.id);
                Some((path, before, after))
            }
            EditorTarget::None => None,
        }
    }

    pub fn revert_card(&mut self, card_type: CardType, id: &str) -> Result<()> {
        match card_type {
            CardType::Concept => {
                self.store.revert_concept_draft(id)?;
                if matches!(&self.editor, EditorTarget::Concept(buf) if buf.card.id == id || buf.original_id.as_deref() == Some(id))
                {
                    if let Some(card) = self.store.concepts().iter().find(|c| c.id == id).cloned() {
                        self.editor = EditorTarget::Concept(ConceptEditorBuffer::from_card(card));
                    } else {
                        self.editor = EditorTarget::None;
                    }
                }
            }
            CardType::Logic => {
                self.store.revert_logic_draft(id)?;
                if matches!(&self.editor, EditorTarget::Logic(buf) if buf.card.id == id || buf.original_id.as_deref() == Some(id))
                {
                    if let Some(card) = self.store.logic_cards().iter().find(|c| c.id == id).cloned() {
                        self.editor = EditorTarget::Logic(LogicEditorBuffer::from_card(card));
                    } else {
                        self.editor = EditorTarget::None;
                    }
                }
            }
        }
        self.recompute();
        self.last_status_message = Some(format!("已撤销卡片「{id}」的本地草稿改动。"));
        Ok(())
    }

    pub fn revert_all(&mut self) -> Result<()> {
        self.store.revert_all_drafts()?;
        let next_focus = Self::pick_initial_focus(&self.store.dag_report(), self.store.concepts());
        self.focus_id = next_focus.clone();
        self.editor = next_focus
            .as_deref()
            .and_then(|id| self.store.concepts().iter().find(|c| c.id == id).cloned())
            .map(ConceptEditorBuffer::from_card)
            .map(EditorTarget::Concept)
            .unwrap_or(EditorTarget::None);
        self.recompute();
        self.last_status_message = Some("已撤销全部本地草稿改动，恢复至基线版本。".to_string());
        Ok(())
    }

    pub fn set_graph_view_mode(&mut self, mode: GraphViewMode) {
        self.config.graph_view_mode = mode;
        let _ = self.config.save(&self.config_path);
        self.recompute();
    }

    pub fn set_layout_direction(&mut self, dir: LayoutDirection) {
        self.config.layout_direction = dir;
        let _ = self.config.save(&self.config_path);
        self.recompute();
    }

    pub fn set_subtree_hops(&mut self, hops: usize) {
        self.config.subtree_hops = hops.clamp(1, 8);
        let _ = self.config.save(&self.config_path);
        self.recompute();
    }

    pub fn fit_viewport(&mut self, viewport_w: f32, viewport_h: f32) {
        self.viewport.fit_to_bounds(
            self.graph_layout.bounds_width,
            self.graph_layout.bounds_height,
            viewport_w,
            viewport_h,
        );
    }

    pub fn bracket_suggestions(
        &self,
        text: &str,
        caret_byte_idx: usize,
    ) -> Option<(BracketTrigger, Vec<SuggestionItem>)> {
        let trigger = detect_bracket_trigger(text, caret_byte_idx)?;
        let exclude_id = match &self.editor {
            EditorTarget::Concept(buf) => Some(buf.card.id.as_str()),
            _ => None,
        };
        let items = query_bracket_suggestions(
            self.store.concepts(),
            &self.preview_dag,
            exclude_id,
            &trigger.query,
        );
        Some((trigger, items))
    }

    pub fn preview_export_bundle(&self) -> ExportDatasetBundle {
        build_export_datasets(
            self.store.concepts(),
            self.store.logic_cards(),
            &self.store_dag,
            &self.store_validation,
        )
    }

    pub fn export_jsonl_to_dir(&mut self, out_dir: &Path) -> Result<ExportStats> {
        self.recompute();
        if !self.store_dag.cycles.is_empty() {
            let paths = self
                .store_dag
                .cycles
                .iter()
                .map(|c| c.path_display.as_str())
                .collect::<Vec<_>>()
                .join("；");
            return Err(WorldTreeError::ValidationBlocked(format!(
                "无法导出 JSONL：检测到循环依赖闭环：{paths}"
            )));
        }
        if !self.store_validation.can_submit {
            let summary = self
                .store_validation
                .issues
                .iter()
                .filter(|i| i.severity == ValidationSeverity::Error)
                .take(3)
                .map(|i| format!("{}（{}）", i.card_title, i.message))
                .collect::<Vec<_>>()
                .join("；");
            return Err(WorldTreeError::ValidationBlocked(format!(
                "无法导出 JSONL：存在 {} 个阻断错误：{summary}",
                self.store_validation.error_count
            )));
        }

        let bundle = self.preview_export_bundle();
        write_export_bundle(&bundle, out_dir)?;
        let stats = bundle.stats.clone();
        self.last_export_bundle = Some(bundle);
        self.last_status_message = Some(format!(
            "已导出 {} 条训练语料至：{}",
            stats.merged_samples,
            out_dir.display()
        ));
        Ok(stats)
    }

    pub fn update_repo_config(&mut self, cfg: RepoConfig) -> Result<()> {
        self.store.update_repo_config(cfg)
    }

    pub fn set_git_client_options(&mut self, options: GitClientOptions) -> Result<()> {
        self.git_client = Arc::new(GitHostClient::with_options(options)?);
        Ok(())
    }

    pub fn gitee_notice(&self) -> &'static str {
        GITEE_NO_DEVICE_FLOW_NOTICE
    }

    pub async fn start_github_device_flow(&mut self) -> Result<DeviceCodeInfo> {
        let cfg = self.store.repo_config().clone();
        let info = self.git_client.request_github_device_code(&cfg).await?;
        self.github_device_code = Some(info.clone());
        Ok(info)
    }

    pub async fn poll_github_device_flow(&mut self) -> Result<DeviceTokenPoll> {
        let Some(info) = &self.github_device_code else {
            return Err(WorldTreeError::InvalidConfig(
                "尚未生成 GitHub 设备配对码，请先点击获取配对码。".to_string(),
            ));
        };
        let mut cfg = self.store.repo_config().clone();
        let poll = self
            .git_client
            .poll_github_device_token(&cfg, &info.device_code)
            .await?;
        match &poll {
            DeviceTokenPoll::Pending {
                suggested_interval_secs,
                ..
            } => {
                if let Some(d) = &mut self.github_device_code {
                    d.interval = *suggested_interval_secs;
                }
            }
            DeviceTokenPoll::Authorized {
                access_token,
                username,
            } => {
                cfg.token = access_token.clone();
                cfg.username = username.clone();
                self.store.update_repo_config(cfg)?;
                self.github_device_code = None;
                self.last_status_message = Some(format!("GitHub 授权成功：@{username}"));
            }
        }
        Ok(poll)
    }

    pub fn gitee_authorize_url(&self, redirect_uri: &str, state: &str) -> Result<String> {
        GitHostClient::gitee_oauth_authorize_url(self.store.repo_config(), redirect_uri, state)
    }

    pub async fn exchange_gitee_code(
        &mut self,
        code: &str,
        redirect_uri: &str,
    ) -> Result<AuthIdentity> {
        let mut cfg = self.store.repo_config().clone();
        let identity = self
            .git_client
            .exchange_gitee_oauth_code(&cfg, code, redirect_uri)
            .await?;
        cfg.token = identity.access_token.clone();
        cfg.username = identity.username.clone();
        self.store.update_repo_config(cfg)?;
        self.last_status_message = Some(format!("Gitee 授权成功：@{}", identity.username));
        Ok(identity)
    }

    pub async fn sync_upstream(&mut self, overwrite_dirty: bool) -> Result<SyncApplyOutcome> {
        let cfg = self.store.repo_config().clone();
        let snapshot = self.git_client.sync_upstream_corpus(&cfg).await?;
        let outcome = self
            .store
            .apply_synced_snapshot(snapshot, overwrite_dirty)?;
        self.recompute();
        self.last_status_message = Some(format!(
            "上游同步完成：更新 {} 个概念、{} 个逻辑卡片。",
            outcome.updated_concepts, outcome.updated_logic
        ));
        Ok(outcome)
    }

    pub async fn submit_contribution_pr(&mut self) -> Result<ContributionRecord> {
        self.recompute();
        if !self.store_dag.cycles.is_empty() {
            let paths = self
                .store_dag
                .cycles
                .iter()
                .map(|c| c.path_display.as_str())
                .collect::<Vec<_>>()
                .join("；");
            return Err(WorldTreeError::ValidationBlocked(format!(
                "无法提交 PR：存在循环依赖闭环：{paths}"
            )));
        }
        if !self.store_validation.can_submit {
            return Err(WorldTreeError::ValidationBlocked(format!(
                "无法提交 PR：存在 {} 个阻断性校验错误，请先在右侧质检面板修复。",
                self.store_validation.error_count
            )));
        }

        let changes = self.store.compute_draft_changes();
        if changes.is_empty() {
            return Err(WorldTreeError::ValidationBlocked(
                "当前没有需要提交的本地草稿变更。".to_string(),
            ));
        }

        let cfg = self.store.repo_config().clone();
        let token = cfg.token.trim().to_string();
        if token.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "请先完成平台 OAuth 授权或填写访问令牌（Token）。".to_string(),
            ));
        }

        let mut latest_steps: Vec<SubmitProgressStep> = Vec::new();
        let record = self
            .git_client
            .submit_contribution_pr(
                &cfg,
                &token,
                &changes,
                &self.store_dag,
                &self.store_validation,
                |steps| {
                    latest_steps = steps.to_vec();
                },
            )
            .await;

        self.submit_steps = latest_steps;
        let record = record?;
        self.store.mark_changes_committed(record.clone(), &changes)?;
        self.recompute();
        self.last_status_message = Some(format!("PR 提交成功：{}", record.pr_url));
        Ok(record)
    }

    pub async fn refresh_pr_statuses(&mut self) -> Result<Vec<ContributionRecord>> {
        let cfg = self.store.repo_config().clone();
        let token = cfg.token.trim().to_string();
        if token.is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "刷新 PR 状态前请先配置访问令牌（Token）。".to_string(),
            ));
        }
        let records: Vec<ContributionRecord> = self
            .store
            .contributions()
            .iter()
            .filter(|r| r.pr_number.is_some())
            .cloned()
            .collect();
        let mut updated = Vec::new();
        for rec in records {
            if let Some(num) = rec.pr_number {
                let mut refreshed = self.git_client.fetch_pr_status(&cfg, &token, num).await?;
                refreshed.id = rec.id.clone();
                refreshed.changed_count = rec.changed_count;
                if refreshed.branch_name.is_empty() {
                    refreshed.branch_name = rec.branch_name.clone();
                }
                self.store.update_contribution_record(refreshed.clone())?;
                updated.push(refreshed);
            }
        }
        Ok(updated)
    }

    fn validate_workspace_path(dir: &Path) -> Result<()> {
        if dir.as_os_str().is_empty() {
            return Err(WorldTreeError::InvalidConfig(
                "工作目录路径不能为空。".to_string(),
            ));
        }
        if dir.exists() && !dir.is_dir() {
            return Err(WorldTreeError::InvalidConfig(format!(
                "工作目录路径指向了一个文件而非文件夹：{}",
                dir.display()
            )));
        }
        Ok(())
    }

    fn pick_initial_focus(dag: &DagReport, concepts: &[ConceptCard]) -> Option<String> {
        if let Some(k) = concepts.iter().find(|c| c.title == "知识" || c.id == "knowledge") {
            return Some(k.id.clone());
        }
        dag.nodes
            .values()
            .filter(|n| !n.is_red_link)
            .max_by(|a, b| a.depth.cmp(&b.depth).then_with(|| b.id.cmp(&a.id)))
            .map(|n| n.id.clone())
            .or_else(|| concepts.first().map(|c| c.id.clone()))
    }
}
