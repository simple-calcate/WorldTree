use worldtree_core::{
    BoundaryExample, ConceptCard, ConceptStatus, DagReport, DialogueBranch, DialogueRole,
    DialogueTurn, DialogueType, ExampleKind, LogicCard, LogicType, ValidationReport,
    build_dag_report, parse_concept_markdown, parse_logic_markdown, sanitize_card_id,
    serialize_concept_markdown, serialize_logic_markdown, slugify_term, slugify_term_with_prefix,
    validate_corpus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EditorMode {
    #[default]
    Form,
    Markdown,
    Diff,
}

#[derive(Debug, Clone)]
pub struct ConceptEditorBuffer {
    pub original_id: Option<String>,
    pub card: ConceptCard,
    pub markdown_source: String,
    pub parse_error: Option<String>,
    pub dirty: bool,
}

impl ConceptEditorBuffer {
    pub fn from_card(card: ConceptCard) -> Self {
        let markdown_source = serialize_concept_markdown(&card);
        Self {
            original_id: Some(card.id.clone()),
            card,
            markdown_source,
            parse_error: None,
            dirty: false,
        }
    }

    pub fn new_blank(title: &str) -> Self {
        Self::new_blank_with_existing_ids(title, std::iter::empty())
    }

    pub fn new_blank_with_existing_ids<'a>(
        title: &str,
        existing_ids: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let clean_title = title.trim();
        let base_id = if clean_title.is_empty() {
            "new_concept".to_string()
        } else {
            slugify_term(clean_title)
        };
        let id = disambiguate_id(&base_id, existing_ids, None);
        let card = ConceptCard {
            id: id.clone(),
            title: clean_title.to_string(),
            status: ConceptStatus::Active,
            aliases: Vec::new(),
            definition: String::new(),
            anchor_criterion: String::new(),
            examples: vec![BoundaryExample {
                id: format!("ex_{id}_1"),
                kind: ExampleKind::Negative,
                content: String::new(),
                reason: String::new(),
            }],
            dialogues: vec![DialogueBranch {
                id: format!("dlg_{id}_1"),
                title: "边界压测追问".to_string(),
                branch_type: DialogueType::BoundaryProbe,
                turns: vec![
                    DialogueTurn {
                        id: format!("turn_{id}_1"),
                        role: DialogueRole::User,
                        content: String::new(),
                    },
                    DialogueTurn {
                        id: format!("turn_{id}_2"),
                        role: DialogueRole::Assistant,
                        content: String::new(),
                    },
                ],
            }],
            raw_markdown: None,
        };
        let markdown_source = serialize_concept_markdown(&card);
        Self {
            original_id: None,
            card,
            markdown_source,
            parse_error: None,
            dirty: true,
        }
    }

    pub fn sync_from_form(&mut self) {
        self.markdown_source = serialize_concept_markdown(&self.card);
        self.parse_error = None;
        self.dirty = true;
    }

    pub fn sync_from_markdown(&mut self, raw_md: &str) -> Result<(), String> {
        self.markdown_source = raw_md.to_string();
        self.dirty = true;
        if let Err(msg) = validate_frontmatter_yaml(raw_md) {
            self.parse_error = Some(msg.clone());
            return Err(msg);
        }
        match parse_concept_markdown(raw_md, self.original_id.as_deref()) {
            Ok(mut parsed) => {
                if parsed.id.trim().is_empty() {
                    if let Some(orig) = &self.original_id {
                        parsed.id = orig.clone();
                    } else if !parsed.title.trim().is_empty() {
                        parsed.id = slugify_term(&parsed.title);
                    }
                }
                if let Err(err) = sanitize_card_id(&parsed.id) {
                    let msg = err.to_string();
                    self.parse_error = Some(msg.clone());
                    return Err(msg);
                }
                self.card = parsed;
                self.parse_error = None;
                Ok(())
            }
            Err(err) => {
                let msg = format!("概念 Markdown 解析失败：{err}");
                self.parse_error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.card.title = title.into();
        if self.original_id.is_none() && !self.card.title.trim().is_empty() {
            self.card.id = slugify_term(&self.card.title);
        }
        self.sync_from_form();
    }

    pub fn set_status(&mut self, status: ConceptStatus) {
        self.card.status = status;
        self.sync_from_form();
    }

    pub fn set_aliases_csv(&mut self, csv: &str) {
        self.card.aliases = csv
            .split([',', '，', ';', '；'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.sync_from_form();
    }

    pub fn set_definition(&mut self, definition: impl Into<String>) {
        self.card.definition = definition.into();
        self.sync_from_form();
    }

    pub fn set_anchor_criterion(&mut self, criterion: impl Into<String>) {
        self.card.anchor_criterion = criterion.into();
        self.sync_from_form();
    }

    pub fn add_example(&mut self, kind: ExampleKind) {
        let next_idx = self.card.examples.len() + 1;
        self.card.examples.push(BoundaryExample {
            id: format!("ex_{}_{next_idx}", self.card.id),
            kind,
            content: String::new(),
            reason: String::new(),
        });
        self.sync_from_form();
    }

    pub fn update_example(
        &mut self,
        index: usize,
        kind: ExampleKind,
        content: String,
        reason: String,
    ) {
        if let Some(ex) = self.card.examples.get_mut(index) {
            ex.kind = kind;
            ex.content = content;
            ex.reason = reason;
            self.sync_from_form();
        }
    }

    pub fn remove_example(&mut self, index: usize) {
        if index < self.card.examples.len() {
            self.card.examples.remove(index);
            self.sync_from_form();
        }
    }

    pub fn add_dialogue_branch(&mut self, branch_type: DialogueType) {
        let next_idx = self.card.dialogues.len() + 1;
        self.card.dialogues.push(DialogueBranch {
            id: format!("dlg_{}_{next_idx}", self.card.id),
            title: branch_type.label().to_string(),
            branch_type,
            turns: vec![
                DialogueTurn {
                    id: format!("turn_{}_{next_idx}_1", self.card.id),
                    role: DialogueRole::User,
                    content: String::new(),
                },
                DialogueTurn {
                    id: format!("turn_{}_{next_idx}_2", self.card.id),
                    role: DialogueRole::Assistant,
                    content: String::new(),
                },
            ],
        });
        self.sync_from_form();
    }

    pub fn update_dialogue_branch_meta(
        &mut self,
        branch_idx: usize,
        title: String,
        branch_type: DialogueType,
    ) {
        if let Some(branch) = self.card.dialogues.get_mut(branch_idx) {
            branch.title = title;
            branch.branch_type = branch_type;
            self.sync_from_form();
        }
    }

    pub fn remove_dialogue_branch(&mut self, branch_idx: usize) {
        if branch_idx < self.card.dialogues.len() {
            self.card.dialogues.remove(branch_idx);
            self.sync_from_form();
        }
    }

    pub fn add_dialogue_turn(&mut self, branch_idx: usize, role: DialogueRole) {
        if let Some(branch) = self.card.dialogues.get_mut(branch_idx) {
            let next_idx = branch.turns.len() + 1;
            branch.turns.push(DialogueTurn {
                id: format!("turn_{}_{branch_idx}_{next_idx}", self.card.id),
                role,
                content: String::new(),
            });
            self.sync_from_form();
        }
    }

    pub fn update_dialogue_turn(
        &mut self,
        branch_idx: usize,
        turn_idx: usize,
        role: DialogueRole,
        content: String,
    ) {
        if let Some(branch) = self.card.dialogues.get_mut(branch_idx)
            && let Some(turn) = branch.turns.get_mut(turn_idx)
        {
            turn.role = role;
            turn.content = content;
            self.sync_from_form();
        }
    }

    pub fn remove_dialogue_turn(&mut self, branch_idx: usize, turn_idx: usize) {
        if let Some(branch) = self.card.dialogues.get_mut(branch_idx)
            && turn_idx < branch.turns.len()
        {
            branch.turns.remove(turn_idx);
            self.sync_from_form();
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogicEditorBuffer {
    pub original_id: Option<String>,
    pub card: LogicCard,
    pub markdown_source: String,
    pub parse_error: Option<String>,
    pub dirty: bool,
}

impl LogicEditorBuffer {
    pub fn from_card(card: LogicCard) -> Self {
        let markdown_source = serialize_logic_markdown(&card);
        Self {
            original_id: Some(card.id.clone()),
            card,
            markdown_source,
            parse_error: None,
            dirty: false,
        }
    }

    pub fn new_blank(title: &str) -> Self {
        Self::new_blank_with_existing_ids(title, std::iter::empty())
    }

    pub fn new_blank_with_existing_ids<'a>(
        title: &str,
        existing_ids: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        let clean_title = title.trim();
        let base_id = if clean_title.is_empty() {
            "logic_new_rule".to_string()
        } else {
            slugify_term_with_prefix(clean_title, "logic")
        };
        let id = disambiguate_id(&base_id, existing_ids, None);
        let card = LogicCard {
            id,
            title: clean_title.to_string(),
            category: LogicType::ConceptAxiomDeduction,
            related_concepts: Vec::new(),
            premise: String::new(),
            steps: vec![String::new(), String::new()],
            conclusion: String::new(),
            raw_markdown: None,
        };
        let markdown_source = serialize_logic_markdown(&card);
        Self {
            original_id: None,
            card,
            markdown_source,
            parse_error: None,
            dirty: true,
        }
    }

    pub fn sync_from_form(&mut self) {
        self.markdown_source = serialize_logic_markdown(&self.card);
        self.parse_error = None;
        self.dirty = true;
    }

    pub fn sync_from_markdown(&mut self, raw_md: &str) -> Result<(), String> {
        self.markdown_source = raw_md.to_string();
        self.dirty = true;
        if let Err(msg) = validate_frontmatter_yaml(raw_md) {
            self.parse_error = Some(msg.clone());
            return Err(msg);
        }
        match parse_logic_markdown(raw_md, self.original_id.as_deref()) {
            Ok(mut parsed) => {
                if parsed.id.trim().is_empty() {
                    if let Some(orig) = &self.original_id {
                        parsed.id = orig.clone();
                    } else if !parsed.title.trim().is_empty() {
                        parsed.id = slugify_term_with_prefix(&parsed.title, "logic");
                    }
                }
                if let Err(err) = sanitize_card_id(&parsed.id) {
                    let msg = err.to_string();
                    self.parse_error = Some(msg.clone());
                    return Err(msg);
                }
                self.card = parsed;
                self.parse_error = None;
                Ok(())
            }
            Err(err) => {
                let msg = format!("逻辑卡片 Markdown 解析失败：{err}");
                self.parse_error = Some(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn set_title(&mut self, title: impl Into<String>) {
        self.card.title = title.into();
        if self.original_id.is_none() && !self.card.title.trim().is_empty() {
            self.card.id = slugify_term_with_prefix(&self.card.title, "logic");
        }
        self.sync_from_form();
    }

    pub fn set_category(&mut self, category: LogicType) {
        self.card.category = category;
        self.sync_from_form();
    }

    pub fn set_related_concepts_csv(&mut self, csv: &str) {
        self.card.related_concepts = csv
            .split([',', '，', ';', '；'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        self.sync_from_form();
    }

    pub fn set_premise(&mut self, premise: impl Into<String>) {
        self.card.premise = premise.into();
        self.sync_from_form();
    }

    pub fn add_step(&mut self) {
        self.card.steps.push(String::new());
        self.sync_from_form();
    }

    pub fn update_step(&mut self, index: usize, content: String) {
        if let Some(step) = self.card.steps.get_mut(index) {
            *step = content;
            self.sync_from_form();
        }
    }

    pub fn remove_step(&mut self, index: usize) {
        if index < self.card.steps.len() {
            self.card.steps.remove(index);
            self.sync_from_form();
        }
    }

    pub fn set_conclusion(&mut self, conclusion: impl Into<String>) {
        self.card.conclusion = conclusion.into();
        self.sync_from_form();
    }
}

#[derive(Debug, Clone, Default)]
pub enum EditorTarget {
    #[default]
    None,
    Concept(ConceptEditorBuffer),
    Logic(LogicEditorBuffer),
}

impl EditorTarget {
    pub fn is_dirty(&self) -> bool {
        match self {
            Self::None => false,
            Self::Concept(buf) => buf.dirty,
            Self::Logic(buf) => buf.dirty,
        }
    }

    pub fn parse_error(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Concept(buf) => buf.parse_error.as_deref(),
            Self::Logic(buf) => buf.parse_error.as_deref(),
        }
    }

    pub fn active_card_id(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Concept(buf) => Some(buf.card.id.as_str()),
            Self::Logic(buf) => Some(buf.card.id.as_str()),
        }
    }
}

pub fn compute_live_preview(
    concepts: &[ConceptCard],
    logic_cards: &[LogicCard],
    editor: &EditorTarget,
) -> (DagReport, ValidationReport) {
    let mut working_concepts = concepts.to_vec();
    let mut working_logic = logic_cards.to_vec();

    match editor {
        EditorTarget::None => {}
        EditorTarget::Concept(buf) => {
            let match_key = buf.original_id.as_deref().unwrap_or(buf.card.id.as_str());
            if let Some(pos) = working_concepts.iter().position(|c| c.id == match_key) {
                working_concepts[pos] = buf.card.clone();
            } else if let Some(pos) = working_concepts.iter().position(|c| c.id == buf.card.id) {
                working_concepts[pos] = buf.card.clone();
            } else {
                working_concepts.push(buf.card.clone());
            }
        }
        EditorTarget::Logic(buf) => {
            let match_key = buf.original_id.as_deref().unwrap_or(buf.card.id.as_str());
            if let Some(pos) = working_logic.iter().position(|l| l.id == match_key) {
                working_logic[pos] = buf.card.clone();
            } else if let Some(pos) = working_logic.iter().position(|l| l.id == buf.card.id) {
                working_logic[pos] = buf.card.clone();
            } else {
                working_logic.push(buf.card.clone());
            }
        }
    }

    let dag = build_dag_report(&working_concepts, &working_logic);
    let validation = validate_corpus(&working_concepts, &working_logic, &dag);
    (dag, validation)
}

/// Deterministically disambiguates `base_id` against `existing_ids` by appending `_2`, `_3`, ...
/// while allowing `self_original_id` to keep its own existing ID when updating a saved card.
pub fn disambiguate_id<'a>(
    base_id: &str,
    existing_ids: impl IntoIterator<Item = &'a str>,
    self_original_id: Option<&str>,
) -> String {
    let existing: std::collections::HashSet<&str> = existing_ids.into_iter().collect();
    let trimmed = base_id.trim();
    let clean_base = if trimmed.is_empty() { "item" } else { trimmed };
    if !existing.contains(clean_base) || self_original_id == Some(clean_base) {
        return clean_base.to_string();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{clean_base}_{suffix}");
        if !existing.contains(candidate.as_str()) || self_original_id == Some(candidate.as_str()) {
            return candidate;
        }
        suffix += 1;
    }
}

/// Returns `true` only when the UI input text differs from the target model text,
/// preventing redundant `TextInput::set_text` calls that emit GPUI `InputEvent::Changed`
/// loops or reset cursor/IME composition state.
pub fn should_sync_text(current_ui_text: &str, target_model_text: &str) -> bool {
    current_ui_text != target_model_text
}

/// Validates YAML frontmatter when `---` delimiters are present so syntax errors
/// produce a clear Chinese error message without wiping structured form fields.
pub fn validate_frontmatter_yaml(markdown: &str) -> Result<(), String> {
    let normalized = markdown.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return Ok(());
    };

    let mut search_from = 0usize;
    let mut yaml_end: Option<usize> = None;
    while let Some(pos) = rest[search_from..].find("\n---") {
        let abs_pos = search_from + pos;
        let after = &rest[abs_pos + 4..];
        if after.is_empty() || after.starts_with('\n') {
            yaml_end = Some(abs_pos);
            break;
        }
        search_from = abs_pos + 4;
    }

    let Some(end) = yaml_end else {
        return Err("YAML 头信息缺少闭合的 `---` 分隔线，请检查文件顶部格式。".to_string());
    };

    let yaml_str = &rest[..end];
    match serde_norway::from_str::<serde_norway::Mapping>(yaml_str) {
        Ok(_) => Ok(()),
        Err(err) => Err(format!("YAML 头信息格式有误（已保留当前表单内容）：{err}")),
    }
}
