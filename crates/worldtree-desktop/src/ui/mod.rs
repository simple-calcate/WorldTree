mod dag_canvas;
mod export_panel;
mod left_explorer;
mod pr_modal;
mod right_editor;
mod top_bar;

pub use pr_modal::{
    BrowserCommandSpec, build_open_browser_command, build_open_browser_command_for_os,
    validate_http_browser_url,
};

use crate::autocomplete::{apply_bracket_suggestion, detect_bracket_trigger};
use crate::config::GraphViewMode;
use crate::controller::{DesktopAppController, shared_tokio_runtime};
use crate::editor_sync::{EditorMode, EditorTarget, should_sync_text};
use crate::theme::{
    HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_ERROR, HEX_ERROR_TINT, HEX_PRIMARY, HEX_PRIMARY_TINT,
    HEX_SURFACE, color,
};
use ely_gpui_component::feedback::{Toast, ToastViewport, Toaster};
use ely_gpui_component::forms::{Choice, Highlight, InputEvent, Suggestions, TextInput, replace_trigger};
use ely_gpui_component::overlays::Dialog;
use ely_gpui_component::primitives::{FocusScope, Icon, IconName, Severity};
use ely_gpui_component::secondary;
use ely_gpui_component::theme::ControlSize;
use gpui::{
    App, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription, Window, actions, div,
    prelude::*, px,
};
use std::ops::Range;
use std::path::PathBuf;
use worldtree_core::{
    ConceptStatus, DialogueRole, DialogueType, GitPlatform, LogicType,
    SubmitProgressStep, parse_concept_markdown,
};

actions!(worldtree_workbench, [OpenSearch, SaveDraft, OpenExport]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(secondary!("k"), OpenSearch, None),
        KeyBinding::new(secondary!("s"), SaveDraft, None),
        KeyBinding::new(secondary!("e"), OpenExport, None),
    ]);
}

pub struct ExampleInputRow {
    pub content: Entity<TextInput>,
    pub reason: Entity<TextInput>,
}

pub struct DialogueBranchInputs {
    pub title: Entity<TextInput>,
    pub turns: Vec<Entity<TextInput>>,
}

pub struct WorldTreeWorkbench {
    pub controller: DesktopAppController,
    pub focus: FocusHandle,
    pub toaster: Entity<Toaster>,

    pub sidebar_filter_input: Entity<TextInput>,

    // Concept editor fields
    pub concept_title_input: Entity<TextInput>,
    pub concept_aliases_input: Entity<TextInput>,
    pub concept_definition_input: Entity<TextInput>,
    pub concept_anchor_input: Entity<TextInput>,
    pub markdown_input: Entity<TextInput>,
    pub example_inputs: Vec<ExampleInputRow>,
    pub dialogue_inputs: Vec<DialogueBranchInputs>,

    // Logic editor fields
    pub logic_title_input: Entity<TextInput>,
    pub logic_related_input: Entity<TextInput>,
    pub logic_premise_input: Entity<TextInput>,
    pub logic_conclusion_input: Entity<TextInput>,
    pub logic_step_inputs: Vec<Entity<TextInput>>,

    // Modal inputs & state
    pub show_workspace_dialog: bool,
    pub workspace_path_input: Entity<TextInput>,

    pub show_search_dialog: bool,
    pub global_search_input: Entity<TextInput>,

    pub show_export_panel: bool,
    pub export_dir_input: Entity<TextInput>,
    pub export_result_msg: Option<String>,

    pub show_pr_modal: bool,
    pub pr_owner_input: Entity<TextInput>,
    pub pr_repo_input: Entity<TextInput>,
    pub pr_branch_input: Entity<TextInput>,
    pub pr_client_id_input: Entity<TextInput>,
    pub pr_client_secret_input: Entity<TextInput>,
    pub pr_token_input: Entity<TextInput>,
    pub pr_busy: bool,
    pub pr_sync_busy: bool,
    pub pr_progress_steps: Vec<SubmitProgressStep>,

    // Canvas interaction
    pub canvas_dragging: bool,
    pub last_drag_pos: Option<Point<Pixels>>,
    pub canvas_viewport_size: (f32, f32),

    pub needs_dynamic_rebuild: bool,
    _subscriptions: Vec<Subscription>,
    _dynamic_subscriptions: Vec<Subscription>,
}

impl WorldTreeWorkbench {
    pub fn new(
        controller: DesktopAppController,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let toaster = cx.new(|_| Toaster::default());

        let sidebar_filter_input = cx.new(|cx| {
            TextInput::new(window, cx).placeholder("筛选概念 / 逻辑卡片...")
        });

        let concept_title_input = cx.new(|cx| TextInput::new(window, cx).placeholder("概念标题"));
        let concept_aliases_input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("别名（逗号分隔）"));
        let concept_definition_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(3, 7)
                .placeholder("直白定义：使用 [[概念名]] 建立依赖...")
                .highlighter(wikilink_highlighter)
        });
        let concept_anchor_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(2, 4)
                .placeholder("当状态为 Anchor 时填写可观测判据...")
                .highlighter(wikilink_highlighter)
        });
        let markdown_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(14, 28)
                .placeholder("---\nid: ...\n---")
                .highlighter(wikilink_highlighter)
        });

        let logic_title_input = cx.new(|cx| TextInput::new(window, cx).placeholder("逻辑规则标题"));
        let logic_related_input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("关联概念（逗号分隔）"));
        let logic_premise_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(2, 4)
                .placeholder("推理前提（支持 [[概念名]]）...")
                .highlighter(wikilink_highlighter)
        });
        let logic_conclusion_input = cx.new(|cx| {
            TextInput::new(window, cx)
                .multi_line(2, 4)
                .placeholder("最终结论...")
                .highlighter(wikilink_highlighter)
        });

        let workspace_path_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("输入或选择工作区目录路径...");
            input.set_text(controller.store.root_dir().display().to_string(), cx);
            input
        });

        let global_search_input =
            cx.new(|cx| TextInput::new(window, cx).placeholder("搜索概念、别名、红链或逻辑卡片..."));

        let export_dir_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("导出目录路径...");
            let default_out = controller.store.root_dir().join("exports");
            input.set_text(default_out.display().to_string(), cx);
            input
        });

        let repo_cfg = controller.store.repo_config().clone();
        let pr_owner_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("simple-calcate");
            input.set_text(repo_cfg.owner.clone(), cx);
            input
        });
        let pr_repo_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("WorldTree");
            input.set_text(repo_cfg.repo.clone(), cx);
            input
        });
        let pr_branch_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("main");
            input.set_text(repo_cfg.base_branch.clone(), cx);
            input
        });
        let pr_client_id_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx).placeholder("OAuth Client ID");
            input.set_text(repo_cfg.oauth_client_id.clone(), cx);
            input
        });
        let pr_client_secret_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .masked()
                .placeholder("Gitee OAuth Client Secret (可选)");
            input.set_text(repo_cfg.oauth_client_secret.clone(), cx);
            input
        });
        let pr_token_input = cx.new(|cx| {
            let mut input = TextInput::new(window, cx)
                .masked()
                .placeholder("Personal Access Token (高级用户)");
            input.set_text(repo_cfg.token.clone(), cx);
            input
        });

        let mut subscriptions = Vec::new();

        subscriptions.push(cx.subscribe(&sidebar_filter_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                this.controller.search_query = entity.read(cx).text().to_string();
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&global_search_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&concept_title_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Concept(b) if b.card.title == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                    return;
                }
                this.controller.update_concept_form(|buf| buf.set_title(text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&concept_aliases_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Concept(b) if b.card.aliases.join(", ") == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                    return;
                }
                this.controller
                    .update_concept_form(|buf| buf.set_aliases_csv(&text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(
            &concept_definition_input,
            |this, entity, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Changed) {
                    let text = entity.read(cx).text().to_string();
                    let unchanged = matches!(
                        &this.controller.editor,
                        EditorTarget::Concept(b) if b.card.definition == text
                    );
                    if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                        return;
                    }
                    this.controller
                        .update_concept_form(|buf| buf.set_definition(text));
                    this.sync_markdown_field_only(cx);
                    cx.notify();
                }
            },
        ));

        subscriptions.push(cx.subscribe(&concept_anchor_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Concept(b) if b.card.anchor_criterion == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                    return;
                }
                this.controller
                    .update_concept_form(|buf| buf.set_anchor_criterion(text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&markdown_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let raw_md = entity.read(cx).text().to_string();
                let unchanged = match &this.controller.editor {
                    EditorTarget::Concept(b) => b.markdown_source == raw_md,
                    EditorTarget::Logic(b) => b.markdown_source == raw_md,
                    EditorTarget::None => raw_md.is_empty(),
                };
                if unchanged {
                    return;
                }
                if this.controller.update_editor_markdown(&raw_md).is_ok() {
                    this.sync_form_fields_only(cx);
                    this.needs_dynamic_rebuild = true;
                }
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&logic_title_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Logic(b) if b.card.title == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Logic(_)) {
                    return;
                }
                this.controller.update_logic_form(|buf| buf.set_title(text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&logic_related_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Logic(b) if b.card.related_concepts.join(", ") == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Logic(_)) {
                    return;
                }
                this.controller
                    .update_logic_form(|buf| buf.set_related_concepts_csv(&text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&logic_premise_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Logic(b) if b.card.premise == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Logic(_)) {
                    return;
                }
                this.controller.update_logic_form(|buf| buf.set_premise(text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        subscriptions.push(cx.subscribe(&logic_conclusion_input, |this, entity, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Changed) {
                let text = entity.read(cx).text().to_string();
                let unchanged = matches!(
                    &this.controller.editor,
                    EditorTarget::Logic(b) if b.card.conclusion == text
                );
                if unchanged || !matches!(this.controller.editor, EditorTarget::Logic(_)) {
                    return;
                }
                this.controller
                    .update_logic_form(|buf| buf.set_conclusion(text));
                this.sync_markdown_field_only(cx);
                cx.notify();
            }
        }));

        let mut workbench = Self {
            controller,
            focus,
            toaster,
            sidebar_filter_input,
            concept_title_input,
            concept_aliases_input,
            concept_definition_input,
            concept_anchor_input,
            markdown_input,
            example_inputs: Vec::new(),
            dialogue_inputs: Vec::new(),
            logic_title_input,
            logic_related_input,
            logic_premise_input,
            logic_conclusion_input,
            logic_step_inputs: Vec::new(),
            show_workspace_dialog: false,
            workspace_path_input,
            show_search_dialog: false,
            global_search_input,
            show_export_panel: false,
            export_dir_input,
            export_result_msg: None,
            show_pr_modal: false,
            pr_owner_input,
            pr_repo_input,
            pr_branch_input,
            pr_client_id_input,
            pr_client_secret_input,
            pr_token_input,
            pr_busy: false,
            pr_sync_busy: false,
            pr_progress_steps: Vec::new(),
            canvas_dragging: false,
            last_drag_pos: None,
            canvas_viewport_size: (760.0, 560.0),
            needs_dynamic_rebuild: true,
            _subscriptions: subscriptions,
            _dynamic_subscriptions: Vec::new(),
        };

        workbench.sync_all_editor_inputs(cx);
        workbench.rebuild_dynamic_inputs(window, cx);
        workbench
    }

    pub fn toast(&self, title: impl Into<SharedString>, severity: Severity, cx: &mut App) {
        let title = title.into();
        self.toaster.update(cx, |t, cx| {
            t.push(Toast::new(title).severity(severity), cx);
        });
    }

    fn set_text_if_changed(input: &Entity<TextInput>, target: &str, cx: &mut Context<Self>) {
        if should_sync_text(input.read(cx).text(), target) {
            let target = target.to_string();
            input.update(cx, |i, cx| i.set_text(target, cx));
        }
    }

    pub fn sync_all_editor_inputs(&mut self, cx: &mut Context<Self>) {
        self.sync_form_fields_only(cx);
        self.sync_markdown_field_only(cx);
        self.needs_dynamic_rebuild = true;
    }

    fn sync_markdown_field_only(&mut self, cx: &mut Context<Self>) {
        let md = match &self.controller.editor {
            EditorTarget::Concept(buf) => buf.markdown_source.clone(),
            EditorTarget::Logic(buf) => buf.markdown_source.clone(),
            EditorTarget::None => String::new(),
        };
        Self::set_text_if_changed(&self.markdown_input, &md, cx);
    }

    fn sync_form_fields_only(&mut self, cx: &mut Context<Self>) {
        match &self.controller.editor {
            EditorTarget::Concept(buf) => {
                let title = buf.card.title.clone();
                let aliases = buf.card.aliases.join(", ");
                let def = buf.card.definition.clone();
                let anchor = buf.card.anchor_criterion.clone();
                Self::set_text_if_changed(&self.concept_title_input, &title, cx);
                Self::set_text_if_changed(&self.concept_aliases_input, &aliases, cx);
                Self::set_text_if_changed(&self.concept_definition_input, &def, cx);
                Self::set_text_if_changed(&self.concept_anchor_input, &anchor, cx);
            }
            EditorTarget::Logic(buf) => {
                let title = buf.card.title.clone();
                let related = buf.card.related_concepts.join(", ");
                let premise = buf.card.premise.clone();
                let conclusion = buf.card.conclusion.clone();
                Self::set_text_if_changed(&self.logic_title_input, &title, cx);
                Self::set_text_if_changed(&self.logic_related_input, &related, cx);
                Self::set_text_if_changed(&self.logic_premise_input, &premise, cx);
                Self::set_text_if_changed(&self.logic_conclusion_input, &conclusion, cx);
            }
            EditorTarget::None => {}
        }
    }

    pub fn rebuild_dynamic_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.needs_dynamic_rebuild = false;
        self.example_inputs.clear();
        self.dialogue_inputs.clear();
        self.logic_step_inputs.clear();
        self._dynamic_subscriptions.clear();

        match &self.controller.editor {
            EditorTarget::Concept(buf) => {
                for (ex_idx, ex) in buf.card.examples.iter().enumerate() {
                    let ex_content_val = ex.content.clone();
                    let ex_reason_val = ex.reason.clone();
                    let content = cx.new(|cx| {
                        let mut input = TextInput::new(window, cx)
                            .placeholder("边界示例描述（正例/反例场景）...")
                            .highlighter(wikilink_highlighter);
                        if !ex_content_val.is_empty() {
                            input.set_text(ex_content_val, cx);
                        }
                        input
                    });
                    let reason = cx.new(|cx| {
                        let mut input = TextInput::new(window, cx)
                            .placeholder("判定依据（为何满足或违反边界）...")
                            .highlighter(wikilink_highlighter);
                        if !ex_reason_val.is_empty() {
                            input.set_text(ex_reason_val, cx);
                        }
                        input
                    });
                    let sub_c = cx.subscribe(&content, move |this, entity, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Changed) {
                            let val = entity.read(cx).text().to_string();
                            let unchanged = matches!(
                                &this.controller.editor,
                                EditorTarget::Concept(b) if b.card.examples.get(ex_idx).is_some_and(|item| item.content == val)
                            );
                            if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                                return;
                            }
                            this.controller.update_concept_form(|b| {
                                if let Some(item) = b.card.examples.get_mut(ex_idx) {
                                    item.content = val;
                                    b.sync_from_form();
                                }
                            });
                            this.sync_markdown_field_only(cx);
                            cx.notify();
                        }
                    });
                    let sub_r = cx.subscribe(&reason, move |this, entity, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Changed) {
                            let val = entity.read(cx).text().to_string();
                            let unchanged = matches!(
                                &this.controller.editor,
                                EditorTarget::Concept(b) if b.card.examples.get(ex_idx).is_some_and(|item| item.reason == val)
                            );
                            if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                                return;
                            }
                            this.controller.update_concept_form(|b| {
                                if let Some(item) = b.card.examples.get_mut(ex_idx) {
                                    item.reason = val;
                                    b.sync_from_form();
                                }
                            });
                            this.sync_markdown_field_only(cx);
                            cx.notify();
                        }
                    });
                    self._dynamic_subscriptions.push(sub_c);
                    self._dynamic_subscriptions.push(sub_r);
                    self.example_inputs.push(ExampleInputRow { content, reason });
                }

                for (br_idx, branch) in buf.card.dialogues.iter().enumerate() {
                    let br_title_val = branch.title.clone();
                    let title_input = cx.new(|cx| {
                        let mut input = TextInput::new(window, cx).placeholder("推演分支标题...");
                        if !br_title_val.is_empty() {
                            input.set_text(br_title_val, cx);
                        }
                        input
                    });
                    let sub_t = cx.subscribe(&title_input, move |this, entity, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Changed) {
                            let val = entity.read(cx).text().to_string();
                            let unchanged = matches!(
                                &this.controller.editor,
                                EditorTarget::Concept(b) if b.card.dialogues.get(br_idx).is_some_and(|br| br.title == val)
                            );
                            if unchanged || !matches!(this.controller.editor, EditorTarget::Concept(_)) {
                                return;
                            }
                            this.controller.update_concept_form(|b| {
                                if let Some(br) = b.card.dialogues.get_mut(br_idx) {
                                    br.title = val;
                                    b.sync_from_form();
                                }
                            });
                            this.sync_markdown_field_only(cx);
                            cx.notify();
                        }
                    });
                    self._dynamic_subscriptions.push(sub_t);

                    let mut turn_inputs = Vec::with_capacity(branch.turns.len());
                    for (t_idx, turn) in branch.turns.iter().enumerate() {
                        let turn_val = turn.content.clone();
                        let turn_input = cx.new(|cx| {
                            let mut input = TextInput::new(window, cx)
                                .multi_line(2, 5)
                                .placeholder("输入追问或推演回复...")
                                .highlighter(wikilink_highlighter);
                            if !turn_val.is_empty() {
                                input.set_text(turn_val, cx);
                            }
                            input
                        });
                        let sub_turn = cx.subscribe(
                            &turn_input,
                            move |this, entity, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Changed) {
                                    let val = entity.read(cx).text().to_string();
                                    let unchanged = matches!(
                                        &this.controller.editor,
                                        EditorTarget::Concept(b) if b.card.dialogues.get(br_idx).and_then(|br| br.turns.get(t_idx)).is_some_and(|t| t.content == val)
                                    );
                                    if unchanged
                                        || !matches!(this.controller.editor, EditorTarget::Concept(_))
                                    {
                                        return;
                                    }
                                    this.controller.update_concept_form(|b| {
                                        if let Some(br) = b.card.dialogues.get_mut(br_idx)
                                            && let Some(t) = br.turns.get_mut(t_idx)
                                        {
                                            t.content = val;
                                            b.sync_from_form();
                                        }
                                    });
                                    this.sync_markdown_field_only(cx);
                                    cx.notify();
                                }
                            },
                        );
                        self._dynamic_subscriptions.push(sub_turn);
                        turn_inputs.push(turn_input);
                    }
                    self.dialogue_inputs.push(DialogueBranchInputs {
                        title: title_input,
                        turns: turn_inputs,
                    });
                }
            }
            EditorTarget::Logic(buf) => {
                for (s_idx, step_text) in buf.card.steps.iter().enumerate() {
                    let val = step_text.clone();
                    let input = cx.new(|cx| {
                        let mut inp = TextInput::new(window, cx)
                            .multi_line(1, 4)
                            .placeholder(format!("第 {} 步推导过程...", s_idx + 1))
                            .highlighter(wikilink_highlighter);
                        if !val.is_empty() {
                            inp.set_text(val, cx);
                        }
                        inp
                    });
                    let sub = cx.subscribe(&input, move |this, entity, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Changed) {
                            let val = entity.read(cx).text().to_string();
                            let unchanged = matches!(
                                &this.controller.editor,
                                EditorTarget::Logic(b) if b.card.steps.get(s_idx).is_some_and(|s| s == &val)
                            );
                            if unchanged || !matches!(this.controller.editor, EditorTarget::Logic(_)) {
                                return;
                            }
                            this.controller.update_logic_form(|b| {
                                b.update_step(s_idx, val);
                            });
                            this.sync_markdown_field_only(cx);
                            cx.notify();
                        }
                    });
                    self._dynamic_subscriptions.push(sub);
                    self.logic_step_inputs.push(input);
                }
            }
            EditorTarget::None => {}
        }
    }

    pub fn wrap_with_bracket_suggestions(
        &self,
        id: impl Into<gpui::ElementId>,
        input_entity: &Entity<TextInput>,
        field: impl IntoElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = input_entity.read(cx);
        let text = state.text().to_string();
        let caret = state.cursor();
        let mut trigger_offset = None;
        let mut rows: Vec<Choice> = Vec::new();
        let mut insert_terms: Vec<String> = Vec::new();

        if let Some((trigger, suggestions)) = self.controller.bracket_suggestions(&text, caret) {
            trigger_offset = Some(trigger.start_byte);
            for item in suggestions {
                let mut choice = Choice::new(item.term.clone(), format!("[[{}]]", item.term))
                    .note(format!("{} · {}", item.kind.badge_label(), item.summary));
                choice = match item.kind {
                    crate::autocomplete::SuggestionKind::Anchor => choice.icon(IconName::Pin),
                    crate::autocomplete::SuggestionKind::Concept => choice.icon(IconName::BookOpen),
                    crate::autocomplete::SuggestionKind::RedLink => choice.icon(IconName::Link),
                };
                insert_terms.push(item.term);
                rows.push(choice);
            }
            let q = trigger
                .query
                .split('|')
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if !q.is_empty() && !insert_terms.iter().any(|t| t == &q) {
                rows.push(
                    Choice::new(q.clone(), format!("+ 引用新红链 [[{q}]]"))
                        .icon(IconName::Plus)
                        .note("标记为待定义"),
                );
                insert_terms.push(q);
            }
        }

        let input_for_pick = input_entity.clone();
        let trigger_start = trigger_offset.unwrap_or(0);
        let pick = std::rc::Rc::new(move |idx: usize, _window: &mut Window, cx: &mut App| {
            if let Some(term) = insert_terms.get(idx) {
                let current_text = input_for_pick.read(cx).text().to_string();
                let current_caret = input_for_pick.read(cx).cursor();
                if let Some(trig) = detect_bracket_trigger(&current_text, current_caret) {
                    let (updated, _) = apply_bracket_suggestion(
                        &current_text,
                        trig.start_byte,
                        current_caret,
                        term,
                    );
                    let replacement_end = if current_text[current_caret..].starts_with("]]") {
                        current_caret + 2
                    } else {
                        current_caret
                    };
                    let _ = updated;
                    replace_trigger(
                        &input_for_pick,
                        trig.start_byte,
                        replacement_end,
                        &format!("[[{term}]]"),
                        cx,
                    );
                } else {
                    replace_trigger(
                        &input_for_pick,
                        trigger_start,
                        current_caret,
                        &format!("[[{term}]]"),
                        cx,
                    );
                }
            }
        });

        Suggestions {
            id: id.into(),
            state: input_entity.clone(),
            trigger: trigger_offset,
            rows,
            pick,
        }
        .wrap(field, window, cx)
    }

    pub fn sync_pr_inputs_from_store(&mut self, cx: &mut Context<Self>) {
        let cfg = self.controller.store.repo_config().clone();
        Self::set_text_if_changed(&self.pr_owner_input, &cfg.owner, cx);
        Self::set_text_if_changed(&self.pr_repo_input, &cfg.repo, cx);
        Self::set_text_if_changed(&self.pr_branch_input, &cfg.base_branch, cx);
        Self::set_text_if_changed(&self.pr_client_id_input, &cfg.oauth_client_id, cx);
        Self::set_text_if_changed(&self.pr_client_secret_input, &cfg.oauth_client_secret, cx);
        Self::set_text_if_changed(&self.pr_token_input, &cfg.token, cx);
    }

    pub fn apply_pr_inputs_to_store(&mut self, cx: &App) -> worldtree_core::RepoConfig {
        let mut cfg = self.controller.store.repo_config().clone();
        cfg.owner = self.pr_owner_input.read(cx).text().trim().to_string();
        cfg.repo = self.pr_repo_input.read(cx).text().trim().to_string();
        let branch = self.pr_branch_input.read(cx).text().trim().to_string();
        cfg.base_branch = if branch.is_empty() {
            "main".to_string()
        } else {
            branch
        };
        cfg.oauth_client_id = self.pr_client_id_input.read(cx).text().trim().to_string();
        cfg.oauth_client_secret = self
            .pr_client_secret_input
            .read(cx)
            .text()
            .trim()
            .to_string();
        cfg.token = self.pr_token_input.read(cx).text().trim().to_string();
        let _ = self.controller.update_repo_config(cfg.clone());
        cfg
    }

    pub fn switch_workspace_from_input(
        &mut self,
        path_str: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trimmed = path_str.trim();
        let dir = PathBuf::from(trimmed);
        match self.controller.switch_workspace(&dir) {
            Ok(()) => {
                Self::set_text_if_changed(
                    &self.workspace_path_input,
                    &dir.display().to_string(),
                    cx,
                );
                let default_out = dir.join("exports");
                Self::set_text_if_changed(
                    &self.export_dir_input,
                    &default_out.display().to_string(),
                    cx,
                );
                self.sync_pr_inputs_from_store(cx);
                self.sync_all_editor_inputs(cx);
                self.rebuild_dynamic_inputs(window, cx);
                self.show_workspace_dialog = false;
                self.toast(
                    format!("已切换工作区：{}", dir.display()),
                    Severity::Success,
                    cx,
                );
            }
            Err(err) => {
                self.toast(err.to_string(), Severity::Danger, cx);
            }
        }
        cx.notify();
    }

    fn render_search_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.global_search_input.read(cx).text().trim().to_lowercase();
        let mut results: Vec<(String, String, bool, usize)> = Vec::new();
        for c in self.controller.store.concepts() {
            let match_hit = q.is_empty()
                || c.title.to_lowercase().contains(&q)
                || c.id.to_lowercase().contains(&q)
                || c.aliases.iter().any(|a| a.to_lowercase().contains(&q))
                || c.definition.to_lowercase().contains(&q);
            if match_hit {
                let depth = self
                    .controller
                    .preview_dag
                    .nodes
                    .get(&c.id)
                    .map(|n| n.depth)
                    .unwrap_or(0);
                results.push((c.id.clone(), c.title.clone(), false, depth));
            }
        }
        for r in &self.controller.preview_dag.red_links {
            if q.is_empty() || r.term.to_lowercase().contains(&q) {
                results.push((r.term.clone(), format!("红链：{}", r.term), true, 0));
            }
        }
        results.truncate(12);

        let view_close = cx.entity().clone();
        Dialog::new(
            "global-search-dialog",
            "快速跳转概念 / 红链词条",
            move |_, cx| {
                view_close.update(cx, |this, cx| {
                    this.show_search_dialog = false;
                    cx.notify();
                });
            },
        )
        .detail("输入关键词检索库内概念、别名或待认领红链。")
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .w(px(460.0))
                .child(
                    ely_gpui_component::forms::Input::new(&self.global_search_input)
                        .size(ControlSize::Md)
                        .prefix(Icon::new(IconName::Search))
                        .clearable(),
                )
                .child(
                    div()
                        .id("global-search-results-scroll")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(280.0))
                        .overflow_y_scroll()
                        .children(results.into_iter().map(|(key, label, is_red, depth)| {
                            let key_click = key.clone();
                            div()
                                .id(SharedString::from(format!("search-hit-{key}")))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(color(0xe2e8f0))
                                .bg(if is_red {
                                    color(HEX_ERROR_TINT)
                                } else {
                                    color(0xffffff)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_red {
                                        if let Err(err) =
                                            this.controller.claim_redlink_and_focus(&key_click)
                                        {
                                            this.toast(err.to_string(), Severity::Danger, cx);
                                        } else {
                                            this.sync_all_editor_inputs(cx);
                                            this.rebuild_dynamic_inputs(window, cx);
                                        }
                                    } else {
                                        this.controller.select_concept(&key_click);
                                        this.sync_all_editor_inputs(cx);
                                        this.rebuild_dynamic_inputs(window, cx);
                                    }
                                    this.show_search_dialog = false;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_red {
                                            color(HEX_ERROR)
                                        } else {
                                            color(HEX_PRIMARY)
                                        })
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(color(0x64748b))
                                        .child(if is_red {
                                            "点击认领并新建".to_string()
                                        } else {
                                            format!("L{depth}")
                                        }),
                                )
                        })),
                ),
        )
    }

    fn render_workspace_dialog(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let recent = self.controller.config.recent_workspaces.clone();
        let current_path = self.controller.store.root_dir().display().to_string();

        let view_close = cx.entity().clone();
        Dialog::new(
            "workspace-picker-dialog",
            "工作目录设置（Local-First 本地语料库）",
            move |_, cx| {
                view_close.update(cx, |this, cx| {
                    this.show_workspace_dialog = false;
                    cx.notify();
                });
            },
        )
        .detail("选择或输入本地概念库目录（包含 concepts/、logic/ 与 .worldtree/ 状态）。")
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .w(px(480.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(color(0x44474e))
                        .child(format!("当前工作区：{current_path}")),
                )
                .child({
                    let view_pick = cx.entity().clone();
                    ely_gpui_component::forms::PathInput::new(
                        "workspace-dir-picker",
                        &self.workspace_path_input,
                    )
                    .directories()
                    .on_choose(move |picked: PathBuf, window, cx| {
                        view_pick.update(cx, |this, cx| {
                            this.switch_workspace_from_input(
                                &picked.display().to_string(),
                                window,
                                cx,
                            );
                        });
                    })
                })
                .when(!recent.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color(0x44474e))
                                    .child("最近打开的工作区："),
                            )
                            .children(recent.into_iter().take(5).map(|path| {
                                let p_str = path.display().to_string();
                                let p_click = p_str.clone();
                                div()
                                    .id(SharedString::from(format!("recent-ws-{p_str}")))
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(color(0xe2e8f0))
                                    .bg(color(0xf8fafc))
                                    .text_xs()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.switch_workspace_from_input(&p_click, window, cx);
                                    }))
                                    .child(p_str)
                            })),
                    )
                }),
        )
        .action({
            let view = cx.entity().clone();
            move |close| {
                ely_gpui_component::buttons::Button::new("ws-cancel", "取消")
                    .variant(ely_gpui_component::buttons::ButtonVariant::Outline)
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.show_workspace_dialog = false;
                            cx.notify();
                        });
                        close(window, cx);
                    })
            }
        })
        .action({
            let view = cx.entity().clone();
            move |close| {
                ely_gpui_component::buttons::Button::new("ws-apply", "切换工作区")
                    .variant(ely_gpui_component::buttons::ButtonVariant::Primary)
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            let path_str = this.workspace_path_input.read(cx).text().to_string();
                            this.switch_workspace_from_input(&path_str, window, cx);
                        });
                        close(window, cx);
                    })
            }
        })
    }
}

impl Render for WorldTreeWorkbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.needs_dynamic_rebuild {
            self.rebuild_dynamic_inputs(window, cx);
        }

        FocusScope::new(&self.focus).root().size_full().child(
            div()
                .on_action(cx.listener(|this, _: &OpenSearch, _, cx| {
                    this.show_search_dialog = true;
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &SaveDraft, _, cx| {
                    match this.controller.save_active_draft() {
                        Ok(()) => this.toast("已保存当前卡片草稿。", Severity::Success, cx),
                        Err(e) => this.toast(e.to_string(), Severity::Danger, cx),
                    }
                    cx.notify();
                }))
                .on_action(cx.listener(|this, _: &OpenExport, _, cx| {
                    this.show_export_panel = true;
                    cx.notify();
                }))
                .flex()
                .flex_col()
                .size_full()
                .bg(color(HEX_SURFACE))
                .text_color(color(0x111c2d))
                .relative()
                .child(self.render_top_bar(cx))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(self.render_left_explorer(cx))
                        .child(self.render_dag_canvas(cx))
                        .child(self.render_right_editor(window, cx)),
                )
                .when(self.show_workspace_dialog, |root| {
                    root.child(self.render_workspace_dialog(cx))
                })
                .when(self.show_search_dialog, |root| {
                    root.child(self.render_search_dialog(cx))
                })
                .when(self.show_export_panel, |root| {
                    root.child(self.render_export_panel(cx))
                })
                .when(self.show_pr_modal, |root| {
                    root.child(self.render_pr_modal(cx))
                })
                .child(ToastViewport::new("worldtree-toasts", &self.toaster)),
        )
    }
}

pub fn wikilink_highlighter(text: &str, _cx: &App) -> Vec<(Range<usize>, Highlight)> {
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_open) = text[cursor..].find("[[") {
        let start = cursor + rel_open;
        if let Some(rel_close) = text[start + 2..].find("]]") {
            let end = start + 2 + rel_close + 2;
            let inner = &text[start + 2..start + 2 + rel_close];
            let is_anchor_hint = inner.contains("人") || inner.contains("环境") || inner.contains("变化") || inner.contains("边界");
            let fg = if is_anchor_hint {
                color(HEX_ANCHOR)
            } else {
                color(HEX_PRIMARY)
            };
            let bg = if is_anchor_hint {
                color(HEX_ANCHOR_TINT)
            } else {
                color(HEX_PRIMARY_TINT)
            };
            spans.push((
                start..end,
                Highlight {
                    background: Some(bg),
                    weight: Some(FontWeight::SEMIBOLD),
                    ..Highlight::new(fg)
                },
            ));
            cursor = end;
        } else {
            spans.push((
                start..text.len(),
                Highlight {
                    background: Some(color(HEX_ERROR_TINT)),
                    weight: Some(FontWeight::SEMIBOLD),
                    ..Highlight::new(color(HEX_ERROR))
                },
            ));
            break;
        }
    }
    spans
}

pub fn spawn_tokio_task<T, F>(
    cx: &mut Context<WorldTreeWorkbench>,
    fut: F,
    on_done: impl FnOnce(&mut WorldTreeWorkbench, anyhow::Result<T>, &mut Context<WorldTreeWorkbench>)
    + 'static,
) where
    T: Send + 'static,
    F: std::future::Future<Output = worldtree_core::Result<T>> + Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel::<anyhow::Result<T>>();
    match shared_tokio_runtime() {
        Ok(rt) => {
            rt.spawn(async move {
                let res = fut.await.map_err(|e| anyhow::anyhow!(e.to_string()));
                let _ = tx.send(res);
            });
        }
        Err(err) => {
            let _ = tx.send(Err(anyhow::anyhow!(err.to_string())));
        }
    }

    cx.spawn(async move |this, cx| {
        let res = match rx.await {
            Ok(r) => r,
            Err(_) => Err(anyhow::anyhow!("后台异步任务已取消")),
        };
        let _ = this.update(cx, |workbench, cx| {
            on_done(workbench, res, cx);
            cx.notify();
        });
    })
    .detach();
}

pub fn status_label(status: ConceptStatus) -> &'static str {
    match status {
        ConceptStatus::Active => "Active · 概念定义",
        ConceptStatus::Anchor => "Anchor · L0 观测锚点",
    }
}

pub fn logic_type_choices() -> Vec<Choice> {
    [
        LogicType::ConceptAxiomDeduction,
        LogicType::Deduction,
        LogicType::InductionAbduction,
        LogicType::Causality,
        LogicType::Fallacy,
    ]
    .into_iter()
    .map(|t| Choice::new(t.as_str(), t.label()))
    .collect()
}

pub fn dialogue_type_choices() -> Vec<Choice> {
    [
        DialogueType::RecursiveUnpacking,
        DialogueType::BoundaryProbe,
        DialogueType::Disambiguation,
        DialogueType::DeLabeling,
    ]
    .into_iter()
    .map(|t| Choice::new(t.as_str(), t.label()))
    .collect()
}

pub fn example_kind_choices() -> Vec<Choice> {
    vec![
        Choice::new("negative", "反例 (Negative)"),
        Choice::new("positive", "正例 (Positive)"),
    ]
}

pub fn dialogue_role_label(role: DialogueRole) -> &'static str {
    match role {
        DialogueRole::User => "追问 (Q)",
        DialogueRole::Assistant => "推演 (A)",
    }
}

pub fn platform_to_str(p: GitPlatform) -> &'static str {
    match p {
        GitPlatform::GitHub => "github",
        GitPlatform::Gitee => "gitee",
    }
}

pub fn view_mode_to_str(m: GraphViewMode) -> &'static str {
    match m {
        GraphViewMode::Subtree => "subtree",
        GraphViewMode::GlobalTopology => "global",
        GraphViewMode::RedLinkPool => "redlink",
    }
}

pub fn editor_mode_to_str(m: EditorMode) -> &'static str {
    match m {
        EditorMode::Form => "form",
        EditorMode::Markdown => "markdown",
        EditorMode::Diff => "diff",
    }
}

pub fn validate_card_parse_helper(md: &str) -> bool {
    parse_concept_markdown(md, None).is_ok()
}
