use crate::dag::build_dag_report;
use crate::diff::compute_line_diff;
use crate::error::{Result, WorldTreeError};
use crate::models::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, ContributionRecord, DagReport,
    DiffLine, DraftAction, DraftChange, ExampleKind, LogicCard, RepoConfig, SyncApplyOutcome,
    SyncedCorpusSnapshot, ValidationReport,
};
use crate::parser::{
    parse_concept_markdown, parse_logic_markdown, serialize_concept_markdown,
    serialize_logic_markdown, slugify_term,
};
use crate::seed::load_embedded_seed_corpus;
use crate::validator::validate_corpus;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWorkspaceState {
    pub schema_version: u32,
    pub baseline_concepts: BTreeMap<String, String>,
    pub baseline_logic: BTreeMap<String, String>,
    pub concepts: Vec<ConceptCard>,
    pub logic_cards: Vec<LogicCard>,
    pub repo_config: RepoConfig,
    pub contributions: Vec<ContributionRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
}

fn read_md_dir_sorted(dir: &Path) -> Result<Vec<(String, String)>> {
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            entries.push((fname, path));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::with_capacity(entries.len());
    for (fname, _path) in entries {
        let checked_path = ensure_file_contained(dir, &fname)?;
        let stem = Path::new(&fname)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&fname)
            .to_string();
        let content = fs::read_to_string(&checked_path)?;
        out.push((stem, content));
    }
    Ok(out)
}

pub fn resolve_corpus_dirs(root: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let concepts_dir = if root.join("concepts").is_dir() {
        Some(root.join("concepts"))
    } else if root.join("seed-corpus").join("concepts").is_dir() {
        Some(root.join("seed-corpus").join("concepts"))
    } else {
        None
    };

    let logic_dir = if root.join("logic").is_dir() {
        Some(root.join("logic"))
    } else if root.join("seed-corpus").join("logic").is_dir() {
        Some(root.join("seed-corpus").join("logic"))
    } else {
        None
    };

    (concepts_dir, logic_dir)
}

pub fn load_corpus_from_dir(root: &Path) -> Result<(Vec<ConceptCard>, Vec<LogicCard>)> {
    let (concepts_dir, logic_dir) = resolve_corpus_dirs(root);
    if concepts_dir.is_none() && logic_dir.is_none() {
        return Err(WorldTreeError::InvalidConfig(format!(
            "目录「{}」下未找到 concepts/ 或 seed-corpus/concepts/。",
            root.display()
        )));
    }

    let mut concepts = Vec::new();
    if let Some(dir) = concepts_dir {
        let rel = if dir == root.join("concepts") {
            "concepts"
        } else {
            "seed-corpus/concepts"
        };
        let checked_dir = ensure_dir_contained(root, rel)?;
        for (stem, raw) in read_md_dir_sorted(&checked_dir)? {
            concepts.push(parse_concept_markdown(&raw, Some(&stem))?);
        }
    }

    let mut logic = Vec::new();
    if let Some(dir) = logic_dir {
        let rel = if dir == root.join("logic") {
            "logic"
        } else {
            "seed-corpus/logic"
        };
        let checked_dir = ensure_dir_contained(root, rel)?;
        for (stem, raw) in read_md_dir_sorted(&checked_dir)? {
            logic.push(parse_logic_markdown(&raw, Some(&stem))?);
        }
    }

    Ok((concepts, logic))
}

pub fn load_corpus_or_seed(root: &Path) -> Result<(Vec<ConceptCard>, Vec<LogicCard>, bool)> {
    let (concepts_dir, logic_dir) = resolve_corpus_dirs(root);
    if concepts_dir.is_none() && logic_dir.is_none() {
        let (concepts, logic) = load_embedded_seed_corpus()?;
        return Ok((concepts, logic, true));
    }
    let (concepts, logic) = load_corpus_from_dir(root)?;
    Ok((concepts, logic, false))
}

/// Validate a card ID (`concepts/<id>.md` or `logic/<id>.md`).
/// Rejects empty strings, path separators, `..`, leading dots, colons, NUL bytes, and control chars.
pub fn sanitize_card_id(id: &str) -> Result<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(WorldTreeError::InvalidConfig(
            "卡片 ID 不能为空。".to_string(),
        ));
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err(WorldTreeError::InvalidConfig(
            "卡片 ID 包含非法控制字符。".to_string(),
        ));
    }
    if trimmed.starts_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return Err(WorldTreeError::InvalidConfig(format!(
            "卡片 ID「{trimmed}」包含非法路径字符，禁止目录跳转。"
        )));
    }
    if trimmed.contains(':') {
        return Err(WorldTreeError::InvalidConfig(format!(
            "卡片 ID「{trimmed}」不能包含冒号或盘符。"
        )));
    }

    let mut comps = Path::new(trimmed).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(os_str)), None) if os_str.to_string_lossy() == trimmed => {
            Ok(trimmed.to_string())
        }
        _ => Err(WorldTreeError::InvalidConfig(format!(
            "卡片 ID「{trimmed}」不是合法的单一文件名标识。"
        ))),
    }
}

/// Validate a relative subdirectory path such as `concepts` or `corpus/concepts`.
/// Rejects empty strings, absolute paths, `..`, backslashes, drive prefixes, hidden segments, and NUL bytes.
pub fn sanitize_rel_subdir(rel: &str) -> Result<String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err(WorldTreeError::InvalidConfig(
            "子目录配置不能为空。".to_string(),
        ));
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err(WorldTreeError::InvalidConfig(
            "子目录配置包含非法控制字符。".to_string(),
        ));
    }
    if trimmed.contains('\\') || trimmed.contains(':') || trimmed.starts_with('/') {
        return Err(WorldTreeError::InvalidConfig(format!(
            "子目录配置「{trimmed}」必须为安全的相对路径。"
        )));
    }

    let trimmed_end = trimmed.trim_end_matches('/');
    if trimmed_end.is_empty() {
        return Err(WorldTreeError::InvalidConfig(
            "子目录配置不能为空。".to_string(),
        ));
    }

    let mut segments = Vec::new();
    for comp in Path::new(trimmed_end).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == "." || s == ".." || s.starts_with('.') {
                    return Err(WorldTreeError::InvalidConfig(format!(
                        "子目录配置「{trimmed}」不允许包含隐藏或跳转目录。"
                    )));
                }
                segments.push(s.to_string());
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(WorldTreeError::InvalidConfig(format!(
                    "子目录配置「{trimmed}」存在越界路径片段。"
                )));
            }
            Component::CurDir => {
                return Err(WorldTreeError::InvalidConfig(format!(
                    "子目录配置「{trimmed}」不允许使用「.」。"
                )));
            }
        }
    }

    if segments.is_empty() {
        return Err(WorldTreeError::InvalidConfig(
            "子目录配置不能为空。".to_string(),
        ));
    }

    Ok(segments.join("/"))
}

fn ensure_dir_contained(root_dir: &Path, rel_subdir: &str) -> Result<PathBuf> {
    let root_canon = fs::canonicalize(root_dir)?;
    let mut current = root_dir.to_path_buf();
    for seg in rel_subdir.split('/') {
        current = current.join(seg);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                let target_canon = fs::canonicalize(&current)?;
                if !target_canon.starts_with(&root_canon) {
                    return Err(WorldTreeError::InvalidConfig(format!(
                        "目录「{}」指向工作区之外，已被安全拦截。",
                        current.display()
                    )));
                }
            }
            let cur_canon = fs::canonicalize(&current)?;
            if !cur_canon.starts_with(&root_canon) {
                return Err(WorldTreeError::InvalidConfig(format!(
                    "目录「{}」越界工作区根目录，已被安全拦截。",
                    current.display()
                )));
            }
        }
    }
    Ok(current)
}

fn ensure_file_contained(dir: &Path, file_name: &str) -> Result<PathBuf> {
    let dir_canon = fs::canonicalize(dir)?;
    let file_path = dir.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&file_path) {
        if meta.file_type().is_symlink() {
            return Err(WorldTreeError::InvalidConfig(format!(
                "文件「{file_name}」为符号链接，禁止越界读写。"
            )));
        }
        let file_canon = fs::canonicalize(&file_path)?;
        if !file_canon.starts_with(&dir_canon) {
            return Err(WorldTreeError::InvalidConfig(format!(
                "文件「{file_name}」越界工作区目录，已被安全拦截。"
            )));
        }
    }
    Ok(file_path)
}

pub struct WorkspaceStore {
    root_dir: PathBuf,
    state_file_path: PathBuf,
    state: PersistedWorkspaceState,
}

impl WorkspaceStore {
    pub fn open(root_dir: impl AsRef<Path>, state_file_path: Option<PathBuf>) -> Result<Self> {
        let root_dir = root_dir.as_ref().to_path_buf();
        fs::create_dir_all(&root_dir)?;
        let state_file_path =
            state_file_path.unwrap_or_else(|| root_dir.join(".worldtree").join("state.json"));

        if state_file_path.is_file() {
            let raw = fs::read_to_string(&state_file_path)?;
            let state: PersistedWorkspaceState = serde_json::from_str(&raw)?;
            sanitize_rel_subdir(&state.repo_config.concepts_dir)?;
            sanitize_rel_subdir(&state.repo_config.logic_dir)?;
            return Ok(Self {
                root_dir,
                state_file_path,
                state,
            });
        }

        let (concepts, logic_cards, used_seed) = load_corpus_or_seed(&root_dir)?;
        let baseline_concepts: BTreeMap<String, String> = concepts
            .iter()
            .map(|c| (c.id.clone(), serialize_concept_markdown(c)))
            .collect();
        let baseline_logic: BTreeMap<String, String> = logic_cards
            .iter()
            .map(|l| (l.id.clone(), serialize_logic_markdown(l)))
            .collect();

        let state = PersistedWorkspaceState {
            schema_version: 1,
            baseline_concepts,
            baseline_logic,
            concepts,
            logic_cards,
            repo_config: RepoConfig::default(),
            contributions: Vec::new(),
            last_synced_at: None,
        };

        let store = Self {
            root_dir,
            state_file_path,
            state,
        };

        if used_seed {
            store.materialize_all_to_disk()?;
        }
        store.persist_state()?;
        Ok(store)
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn state_file_path(&self) -> &Path {
        &self.state_file_path
    }

    pub fn concepts(&self) -> &[ConceptCard] {
        &self.state.concepts
    }

    pub fn logic_cards(&self) -> &[LogicCard] {
        &self.state.logic_cards
    }

    pub fn repo_config(&self) -> &RepoConfig {
        &self.state.repo_config
    }

    pub fn contributions(&self) -> &[ContributionRecord] {
        &self.state.contributions
    }

    pub fn last_synced_at(&self) -> Option<&str> {
        self.state.last_synced_at.as_deref()
    }

    pub fn baseline_concept_markdown(&self, id: &str) -> Option<&str> {
        self.state.baseline_concepts.get(id).map(String::as_str)
    }

    pub fn baseline_logic_markdown(&self, id: &str) -> Option<&str> {
        self.state.baseline_logic.get(id).map(String::as_str)
    }

    pub fn dag_report(&self) -> DagReport {
        build_dag_report(&self.state.concepts, &self.state.logic_cards)
    }

    pub fn validation_report(&self) -> ValidationReport {
        let dag = self.dag_report();
        validate_corpus(&self.state.concepts, &self.state.logic_cards, &dag)
    }

    fn concepts_disk_dir(&self) -> Result<PathBuf> {
        let rel = sanitize_rel_subdir(&self.state.repo_config.concepts_dir)?;
        ensure_dir_contained(&self.root_dir, &rel)
    }

    fn logic_disk_dir(&self) -> Result<PathBuf> {
        let rel = sanitize_rel_subdir(&self.state.repo_config.logic_dir)?;
        ensure_dir_contained(&self.root_dir, &rel)
    }

    fn materialize_all_to_disk(&self) -> Result<()> {
        let c_dir = self.concepts_disk_dir()?;
        let l_dir = self.logic_disk_dir()?;
        for c in &self.state.concepts {
            sanitize_card_id(&c.id)?;
        }
        for l in &self.state.logic_cards {
            sanitize_card_id(&l.id)?;
        }
        fs::create_dir_all(&c_dir)?;
        fs::create_dir_all(&l_dir)?;
        for c in &self.state.concepts {
            let clean_id = sanitize_card_id(&c.id)?;
            let path = ensure_file_contained(&c_dir, &format!("{clean_id}.md"))?;
            fs::write(path, serialize_concept_markdown(c))?;
        }
        for l in &self.state.logic_cards {
            let clean_id = sanitize_card_id(&l.id)?;
            let path = ensure_file_contained(&l_dir, &format!("{clean_id}.md"))?;
            fs::write(path, serialize_logic_markdown(l))?;
        }
        Ok(())
    }

    fn write_concept_file(&self, card: &ConceptCard) -> Result<()> {
        let clean_id = sanitize_card_id(&card.id)?;
        let dir = self.concepts_disk_dir()?;
        fs::create_dir_all(&dir)?;
        let path = ensure_file_contained(&dir, &format!("{clean_id}.md"))?;
        fs::write(path, serialize_concept_markdown(card))?;
        Ok(())
    }

    fn remove_concept_file(&self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        let dir = self.concepts_disk_dir()?;
        if !dir.is_dir() {
            return Ok(());
        }
        let path = ensure_file_contained(&dir, &format!("{clean_id}.md"))?;
        if path.is_file() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn write_logic_file(&self, card: &LogicCard) -> Result<()> {
        let clean_id = sanitize_card_id(&card.id)?;
        let dir = self.logic_disk_dir()?;
        fs::create_dir_all(&dir)?;
        let path = ensure_file_contained(&dir, &format!("{clean_id}.md"))?;
        fs::write(path, serialize_logic_markdown(card))?;
        Ok(())
    }

    fn remove_logic_file(&self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        let dir = self.logic_disk_dir()?;
        if !dir.is_dir() {
            return Ok(());
        }
        let path = ensure_file_contained(&dir, &format!("{clean_id}.md"))?;
        if path.is_file() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn persist_state(&self) -> Result<()> {
        if let Some(parent) = self.state_file_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_name = format!(
            "{}.tmp.{}",
            self.state_file_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("state.json"),
            std::process::id()
        );
        let tmp_path = self.state_file_path.with_file_name(tmp_name);
        let json = serde_json::to_string_pretty(&self.state)?;
        fs::write(&tmp_path, json)?;
        fs::rename(&tmp_path, &self.state_file_path)?;
        Ok(())
    }

    pub fn save_concept(
        &mut self,
        original_id: Option<&str>,
        mut updated: ConceptCard,
    ) -> Result<()> {
        let clean_orig = match original_id {
            Some(orig) => Some(sanitize_card_id(orig)?),
            None => None,
        };
        let mut target_id = updated.id.trim().to_string();
        if target_id.is_empty() {
            target_id = slugify_term(&updated.title);
        }
        target_id = sanitize_card_id(&target_id)?;
        updated.id = target_id.clone();

        // Validate disk destination and write before mutating in-memory state
        if let Some(orig) = clean_orig.as_deref()
            && orig != target_id
        {
            self.remove_concept_file(orig)?;
        }
        self.write_concept_file(&updated)?;

        if let Some(orig) = clean_orig.as_deref() {
            if let Some(pos) = self.state.concepts.iter().position(|c| c.id == orig) {
                self.state.concepts[pos] = updated.clone();
            } else if let Some(pos) = self.state.concepts.iter().position(|c| c.id == target_id) {
                self.state.concepts[pos] = updated.clone();
            } else {
                self.state.concepts.push(updated.clone());
            }
        } else if let Some(pos) = self.state.concepts.iter().position(|c| c.id == target_id) {
            self.state.concepts[pos] = updated.clone();
        } else {
            self.state.concepts.push(updated.clone());
        }

        self.persist_state()
    }

    pub fn delete_concept(&mut self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        self.remove_concept_file(&clean_id)?;
        self.state.concepts.retain(|c| c.id != clean_id);
        self.persist_state()
    }

    pub fn save_logic(&mut self, original_id: Option<&str>, mut updated: LogicCard) -> Result<()> {
        let clean_orig = match original_id {
            Some(orig) => Some(sanitize_card_id(orig)?),
            None => None,
        };
        let mut target_id = updated.id.trim().to_string();
        if target_id.is_empty() {
            target_id = crate::parser::slugify_term_with_prefix(&updated.title, "logic");
        }
        target_id = sanitize_card_id(&target_id)?;
        updated.id = target_id.clone();

        if let Some(orig) = clean_orig.as_deref()
            && orig != target_id
        {
            self.remove_logic_file(orig)?;
        }
        self.write_logic_file(&updated)?;

        if let Some(orig) = clean_orig.as_deref() {
            if let Some(pos) = self.state.logic_cards.iter().position(|c| c.id == orig) {
                self.state.logic_cards[pos] = updated.clone();
            } else if let Some(pos) = self
                .state
                .logic_cards
                .iter()
                .position(|c| c.id == target_id)
            {
                self.state.logic_cards[pos] = updated.clone();
            } else {
                self.state.logic_cards.push(updated.clone());
            }
        } else if let Some(pos) = self
            .state
            .logic_cards
            .iter()
            .position(|c| c.id == target_id)
        {
            self.state.logic_cards[pos] = updated.clone();
        } else {
            self.state.logic_cards.push(updated.clone());
        }

        self.persist_state()
    }

    pub fn delete_logic(&mut self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        self.remove_logic_file(&clean_id)?;
        self.state.logic_cards.retain(|c| c.id != clean_id);
        self.persist_state()
    }

    pub fn claim_redlink(&mut self, term: &str) -> Result<ConceptCard> {
        let clean_term = term.trim();
        if let Some(existing) = self
            .state
            .concepts
            .iter()
            .find(|c| c.title.trim() == clean_term)
        {
            return Ok(existing.clone());
        }

        let base_id = slugify_term(clean_term);
        let existing_ids: HashSet<&str> =
            self.state.concepts.iter().map(|c| c.id.as_str()).collect();
        let mut candidate = base_id.clone();
        let mut suffix = 2usize;
        while existing_ids.contains(candidate.as_str()) {
            candidate = format!("{base_id}_{suffix}");
            suffix += 1;
        }

        let new_card = ConceptCard {
            id: candidate.clone(),
            title: clean_term.to_string(),
            status: ConceptStatus::Active,
            aliases: Vec::new(),
            definition: String::new(),
            anchor_criterion: String::new(),
            examples: vec![BoundaryExample {
                id: format!("ex_init_{candidate}"),
                kind: ExampleKind::Negative,
                content: String::new(),
                reason: String::new(),
            }],
            dialogues: Vec::new(),
            raw_markdown: None,
        };

        self.save_concept(None, new_card.clone())?;
        Ok(new_card)
    }

    pub fn compute_draft_changes(&self) -> Vec<DraftChange> {
        let c_dir = sanitize_rel_subdir(&self.state.repo_config.concepts_dir)
            .unwrap_or_else(|_| "concepts".to_string());
        let l_dir = sanitize_rel_subdir(&self.state.repo_config.logic_dir)
            .unwrap_or_else(|_| "logic".to_string());

        let mut changes = Vec::new();
        let mut current_concept_ids = HashSet::new();

        for card in &self.state.concepts {
            current_concept_ids.insert(card.id.as_str());
            let after_md = serialize_concept_markdown(card);
            let path = format!("{c_dir}/{}.md", card.id);
            match self.state.baseline_concepts.get(&card.id) {
                None => changes.push(DraftChange {
                    path,
                    card_type: CardType::Concept,
                    card_id: card.id.clone(),
                    title: card.title.clone(),
                    action: DraftAction::Added,
                    before_content: String::new(),
                    after_content: after_md,
                }),
                Some(before_md) if before_md.trim() != after_md.trim() => {
                    changes.push(DraftChange {
                        path,
                        card_type: CardType::Concept,
                        card_id: card.id.clone(),
                        title: card.title.clone(),
                        action: DraftAction::Modified,
                        before_content: before_md.clone(),
                        after_content: after_md,
                    });
                }
                _ => {}
            }
        }

        for (id, before_md) in &self.state.baseline_concepts {
            if !current_concept_ids.contains(id.as_str()) {
                let parsed_title = parse_concept_markdown(before_md, Some(id))
                    .map(|c| c.title)
                    .unwrap_or_else(|_| id.clone());
                changes.push(DraftChange {
                    path: format!("{c_dir}/{id}.md"),
                    card_type: CardType::Concept,
                    card_id: id.clone(),
                    title: parsed_title,
                    action: DraftAction::Deleted,
                    before_content: before_md.clone(),
                    after_content: String::new(),
                });
            }
        }

        let mut current_logic_ids = HashSet::new();
        for card in &self.state.logic_cards {
            current_logic_ids.insert(card.id.as_str());
            let after_md = serialize_logic_markdown(card);
            let path = format!("{l_dir}/{}.md", card.id);
            match self.state.baseline_logic.get(&card.id) {
                None => changes.push(DraftChange {
                    path,
                    card_type: CardType::Logic,
                    card_id: card.id.clone(),
                    title: card.title.clone(),
                    action: DraftAction::Added,
                    before_content: String::new(),
                    after_content: after_md,
                }),
                Some(before_md) if before_md.trim() != after_md.trim() => {
                    changes.push(DraftChange {
                        path,
                        card_type: CardType::Logic,
                        card_id: card.id.clone(),
                        title: card.title.clone(),
                        action: DraftAction::Modified,
                        before_content: before_md.clone(),
                        after_content: after_md,
                    });
                }
                _ => {}
            }
        }

        for (id, before_md) in &self.state.baseline_logic {
            if !current_logic_ids.contains(id.as_str()) {
                let parsed_title = parse_logic_markdown(before_md, Some(id))
                    .map(|c| c.title)
                    .unwrap_or_else(|_| id.clone());
                changes.push(DraftChange {
                    path: format!("{l_dir}/{id}.md"),
                    card_type: CardType::Logic,
                    card_id: id.clone(),
                    title: parsed_title,
                    action: DraftAction::Deleted,
                    before_content: before_md.clone(),
                    after_content: String::new(),
                });
            }
        }

        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes
    }

    pub fn diff_concept_draft(&self, id: &str) -> Option<Vec<DiffLine>> {
        let before = self
            .state
            .baseline_concepts
            .get(id)
            .map(String::as_str)
            .unwrap_or("");
        let after = self
            .state
            .concepts
            .iter()
            .find(|c| c.id == id)
            .map(serialize_concept_markdown)
            .unwrap_or_default();
        if before.is_empty() && after.is_empty() {
            return None;
        }
        Some(compute_line_diff(before, &after))
    }

    pub fn diff_logic_draft(&self, id: &str) -> Option<Vec<DiffLine>> {
        let before = self
            .state
            .baseline_logic
            .get(id)
            .map(String::as_str)
            .unwrap_or("");
        let after = self
            .state
            .logic_cards
            .iter()
            .find(|c| c.id == id)
            .map(serialize_logic_markdown)
            .unwrap_or_default();
        if before.is_empty() && after.is_empty() {
            return None;
        }
        Some(compute_line_diff(before, &after))
    }

    pub fn revert_concept_draft(&mut self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        if let Some(baseline_md) = self.state.baseline_concepts.get(&clean_id).cloned() {
            let mut restored = parse_concept_markdown(&baseline_md, Some(&clean_id))?;
            restored.id = sanitize_card_id(&restored.id)?;
            self.write_concept_file(&restored)?;
            if let Some(pos) = self.state.concepts.iter().position(|c| c.id == clean_id) {
                self.state.concepts[pos] = restored;
            } else {
                self.state.concepts.push(restored);
            }
        } else {
            self.remove_concept_file(&clean_id)?;
            self.state.concepts.retain(|c| c.id != clean_id);
        }
        self.persist_state()
    }

    pub fn revert_logic_draft(&mut self, id: &str) -> Result<()> {
        let clean_id = sanitize_card_id(id)?;
        if let Some(baseline_md) = self.state.baseline_logic.get(&clean_id).cloned() {
            let mut restored = parse_logic_markdown(&baseline_md, Some(&clean_id))?;
            restored.id = sanitize_card_id(&restored.id)?;
            self.write_logic_file(&restored)?;
            if let Some(pos) = self.state.logic_cards.iter().position(|c| c.id == clean_id) {
                self.state.logic_cards[pos] = restored;
            } else {
                self.state.logic_cards.push(restored);
            }
        } else {
            self.remove_logic_file(&clean_id)?;
            self.state.logic_cards.retain(|c| c.id != clean_id);
        }
        self.persist_state()
    }

    pub fn revert_all_drafts(&mut self) -> Result<()> {
        let existing_concept_ids: Vec<String> =
            self.state.concepts.iter().map(|c| c.id.clone()).collect();
        for id in existing_concept_ids {
            if !self.state.baseline_concepts.contains_key(&id) {
                self.remove_concept_file(&id)?;
            }
        }
        let existing_logic_ids: Vec<String> = self
            .state
            .logic_cards
            .iter()
            .map(|c| c.id.clone())
            .collect();
        for id in existing_logic_ids {
            if !self.state.baseline_logic.contains_key(&id) {
                self.remove_logic_file(&id)?;
            }
        }

        let mut restored_concepts = Vec::with_capacity(self.state.baseline_concepts.len());
        for (id, md) in &self.state.baseline_concepts {
            let card = parse_concept_markdown(md, Some(id))?;
            self.write_concept_file(&card)?;
            restored_concepts.push(card);
        }

        let mut restored_logic = Vec::with_capacity(self.state.baseline_logic.len());
        for (id, md) in &self.state.baseline_logic {
            let card = parse_logic_markdown(md, Some(id))?;
            self.write_logic_file(&card)?;
            restored_logic.push(card);
        }

        self.state.concepts = restored_concepts;
        self.state.logic_cards = restored_logic;
        self.persist_state()
    }

    pub fn reset_to_seed(&mut self) -> Result<()> {
        for c in &self.state.concepts {
            let _ = self.remove_concept_file(&c.id);
        }
        for l in &self.state.logic_cards {
            let _ = self.remove_logic_file(&l.id);
        }
        let (concepts, logic_cards) = load_embedded_seed_corpus()?;
        self.state.baseline_concepts = concepts
            .iter()
            .map(|c| (c.id.clone(), serialize_concept_markdown(c)))
            .collect();
        self.state.baseline_logic = logic_cards
            .iter()
            .map(|l| (l.id.clone(), serialize_logic_markdown(l)))
            .collect();
        self.state.concepts = concepts;
        self.state.logic_cards = logic_cards;
        self.materialize_all_to_disk()?;
        self.persist_state()
    }

    pub fn update_repo_config(&mut self, mut config: RepoConfig) -> Result<()> {
        config.concepts_dir = sanitize_rel_subdir(&config.concepts_dir)?;
        config.logic_dir = sanitize_rel_subdir(&config.logic_dir)?;
        self.state.repo_config = config;
        self.persist_state()
    }

    pub fn mark_drafts_committed(&mut self, record: ContributionRecord) -> Result<()> {
        let changes = self.compute_draft_changes();
        self.mark_changes_committed(record, &changes)
    }

    pub fn mark_changes_committed(
        &mut self,
        record: ContributionRecord,
        committed_changes: &[DraftChange],
    ) -> Result<()> {
        for ch in committed_changes {
            match ch.card_type {
                CardType::Concept => match ch.action {
                    DraftAction::Added | DraftAction::Modified => {
                        self.state
                            .baseline_concepts
                            .insert(ch.card_id.clone(), ch.after_content.clone());
                    }
                    DraftAction::Deleted => {
                        self.state.baseline_concepts.remove(&ch.card_id);
                    }
                },
                CardType::Logic => match ch.action {
                    DraftAction::Added | DraftAction::Modified => {
                        self.state
                            .baseline_logic
                            .insert(ch.card_id.clone(), ch.after_content.clone());
                    }
                    DraftAction::Deleted => {
                        self.state.baseline_logic.remove(&ch.card_id);
                    }
                },
            }
        }
        self.state.contributions.insert(0, record);
        self.persist_state()
    }

    pub fn update_contribution_record(&mut self, mut record: ContributionRecord) -> Result<()> {
        if let Some(pos) = self
            .state
            .contributions
            .iter()
            .position(|c| c.id == record.id || (c.pr_number.is_some() && c.pr_number == record.pr_number))
        {
            let existing = &self.state.contributions[pos];
            if existing.id != record.id {
                record.id = existing.id.clone();
            }
            if record.changed_count == 0 {
                record.changed_count = existing.changed_count;
            }
            if record.branch_name.is_empty() && !existing.branch_name.is_empty() {
                record.branch_name = existing.branch_name.clone();
            }
            self.state.contributions[pos] = record;
        } else {
            self.state.contributions.insert(0, record);
        }
        self.persist_state()
    }

    pub fn apply_synced_snapshot(
        &mut self,
        snapshot: SyncedCorpusSnapshot,
        overwrite_dirty: bool,
    ) -> Result<SyncApplyOutcome> {
        let _ = self.concepts_disk_dir()?;
        let _ = self.logic_disk_dir()?;

        let draft_changes = self.compute_draft_changes();
        let dirty_concepts: HashSet<String> = draft_changes
            .iter()
            .filter(|d| d.card_type == CardType::Concept)
            .map(|d| d.card_id.clone())
            .collect();
        let dirty_logic: HashSet<String> = draft_changes
            .iter()
            .filter(|d| d.card_type == CardType::Logic)
            .map(|d| d.card_id.clone())
            .collect();

        let mut incoming_concepts: BTreeMap<String, ConceptCard> = BTreeMap::new();
        let mut new_baseline_concepts: BTreeMap<String, String> = BTreeMap::new();
        for f in &snapshot.concepts {
            if !f.id.trim().is_empty() {
                sanitize_card_id(&f.id)?;
            }
            let mut card = parse_concept_markdown(&f.content, Some(&f.id))?;
            card.id = sanitize_card_id(&card.id)?;
            let canonical_md = serialize_concept_markdown(&card);
            new_baseline_concepts.insert(card.id.clone(), canonical_md);
            incoming_concepts.insert(card.id.clone(), card);
        }

        let mut incoming_logic: BTreeMap<String, LogicCard> = BTreeMap::new();
        let mut new_baseline_logic: BTreeMap<String, String> = BTreeMap::new();
        for f in &snapshot.logic {
            if !f.id.trim().is_empty() {
                sanitize_card_id(&f.id)?;
            }
            let mut card = parse_logic_markdown(&f.content, Some(&f.id))?;
            card.id = sanitize_card_id(&card.id)?;
            let canonical_md = serialize_logic_markdown(&card);
            new_baseline_logic.insert(card.id.clone(), canonical_md);
            incoming_logic.insert(card.id.clone(), card);
        }

        let existing_concepts: BTreeMap<String, ConceptCard> = self
            .state
            .concepts
            .iter()
            .map(|c| (c.id.clone(), c.clone()))
            .collect();
        let existing_logic: BTreeMap<String, LogicCard> = self
            .state
            .logic_cards
            .iter()
            .map(|l| (l.id.clone(), l.clone()))
            .collect();

        let mut preserved_dirty_ids = Vec::new();
        let mut removed_clean_ids = Vec::new();
        let mut updated_concepts = 0usize;
        let mut updated_logic = 0usize;

        let mut merged_concepts = Vec::new();
        for (id, up_card) in &incoming_concepts {
            if !overwrite_dirty && dirty_concepts.contains(id) {
                preserved_dirty_ids.push(id.clone());
                if let Some(local) = existing_concepts.get(id) {
                    merged_concepts.push(local.clone());
                } else {
                    self.remove_concept_file(id)?;
                }
                continue;
            }
            self.write_concept_file(up_card)?;
            merged_concepts.push(up_card.clone());
            updated_concepts += 1;
        }
        for (id, local) in &existing_concepts {
            if !incoming_concepts.contains_key(id) {
                if !overwrite_dirty && dirty_concepts.contains(id) {
                    preserved_dirty_ids.push(id.clone());
                    merged_concepts.push(local.clone());
                } else {
                    self.remove_concept_file(id)?;
                    removed_clean_ids.push(id.clone());
                }
            }
        }

        let mut merged_logic = Vec::new();
        for (id, up_card) in &incoming_logic {
            if !overwrite_dirty && dirty_logic.contains(id) {
                preserved_dirty_ids.push(id.clone());
                if let Some(local) = existing_logic.get(id) {
                    merged_logic.push(local.clone());
                } else {
                    self.remove_logic_file(id)?;
                }
                continue;
            }
            self.write_logic_file(up_card)?;
            merged_logic.push(up_card.clone());
            updated_logic += 1;
        }
        for (id, local) in &existing_logic {
            if !incoming_logic.contains_key(id) {
                if !overwrite_dirty && dirty_logic.contains(id) {
                    preserved_dirty_ids.push(id.clone());
                    merged_logic.push(local.clone());
                } else {
                    self.remove_logic_file(id)?;
                    removed_clean_ids.push(id.clone());
                }
            }
        }

        self.state.baseline_concepts = new_baseline_concepts;
        self.state.baseline_logic = new_baseline_logic;
        self.state.concepts = merged_concepts;
        self.state.logic_cards = merged_logic;
        self.state.last_synced_at = Some(snapshot.synced_at);
        self.persist_state()?;

        Ok(SyncApplyOutcome {
            updated_concepts,
            updated_logic,
            preserved_dirty_ids,
            removed_clean_ids,
        })
    }

    pub fn import_corpus_dir(&mut self, source_dir: &Path) -> Result<(usize, usize)> {
        let (concepts, logic_cards) = load_corpus_from_dir(source_dir)?;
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
                l.id = crate::parser::slugify_term_with_prefix(&l.title, "logic");
            }
            l.id = sanitize_card_id(&l.id)?;
            sanitized_logic.push(l);
        }
        let c_count = sanitized_concepts.len();
        let l_count = sanitized_logic.len();
        for c in sanitized_concepts {
            self.save_concept(None, c)?;
        }
        for l in sanitized_logic {
            self.save_logic(None, l)?;
        }
        Ok((c_count, l_count))
    }

    pub fn export_corpus_dir(&self, target_dir: &Path) -> Result<(usize, usize)> {
        for c in &self.state.concepts {
            sanitize_card_id(&c.id)?;
        }
        for l in &self.state.logic_cards {
            sanitize_card_id(&l.id)?;
        }
        fs::create_dir_all(target_dir)?;
        let c_dir = ensure_dir_contained(target_dir, "concepts")?;
        let l_dir = ensure_dir_contained(target_dir, "logic")?;
        fs::create_dir_all(&c_dir)?;
        fs::create_dir_all(&l_dir)?;
        for c in &self.state.concepts {
            let clean_id = sanitize_card_id(&c.id)?;
            let path = ensure_file_contained(&c_dir, &format!("{clean_id}.md"))?;
            fs::write(path, serialize_concept_markdown(c))?;
        }
        for l in &self.state.logic_cards {
            let clean_id = sanitize_card_id(&l.id)?;
            let path = ensure_file_contained(&l_dir, &format!("{clean_id}.md"))?;
            fs::write(path, serialize_logic_markdown(l))?;
        }
        Ok((self.state.concepts.len(), self.state.logic_cards.len()))
    }
}
