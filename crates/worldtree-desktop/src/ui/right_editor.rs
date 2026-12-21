use super::{
    WorldTreeWorkbench, dialogue_role_label, dialogue_type_choices, editor_mode_to_str,
    example_kind_choices, logic_type_choices,
};
use crate::editor_sync::{EditorMode, EditorTarget};
use crate::theme::{
    FONT_HEADLINE, FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_BORDER, HEX_ERROR, HEX_ERROR_TINT,
    HEX_PANEL, HEX_PRIMARY, HEX_TEXT_PRIMARY, HEX_TEXT_SECONDARY, HEX_WARNING, HEX_WARNING_TINT,
    color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant, IconButton, SegmentedControl};
use ely_gpui_component::feedback::Alert;
use ely_gpui_component::forms::{Choice, Input, Select};
use ely_gpui_component::git::{DiffLayout, DiffViewer};
use ely_gpui_component::primitives::{Icon, IconName, Severity};
use ely_gpui_component::theme::{ControlSize, IconSize};
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use worldtree_core::{
    CardType, ConceptStatus, DialogueRole, DialogueType, ExampleKind, LogicType,
    ValidationSeverity, extract_bracket_links,
};

impl WorldTreeWorkbench {
    pub fn render_right_editor(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self.controller.config.right_inspector_width;
        let mode = self.controller.editor_mode;
        let preview_dag = &self.controller.preview_dag;
        let preview_val = &self.controller.preview_validation;

        let (header_title, card_id, is_dirty, parse_err) = match &self.controller.editor {
            EditorTarget::Concept(buf) => (
                format!(
                    "编辑概念：{}",
                    if buf.card.title.trim().is_empty() {
                        "未命名"
                    } else {
                        buf.card.title.as_str()
                    }
                ),
                Some(buf.card.id.clone()),
                buf.dirty,
                buf.parse_error.clone(),
            ),
            EditorTarget::Logic(buf) => (
                format!(
                    "编辑逻辑：{}",
                    if buf.card.title.trim().is_empty() {
                        "未命名"
                    } else {
                        buf.card.title.as_str()
                    }
                ),
                Some(buf.card.id.clone()),
                buf.dirty,
                buf.parse_error.clone(),
            ),
            EditorTarget::None => ("未选择卡片".to_string(), None, false, None),
        };

        let cycle_ok = preview_dag.cycles.is_empty();
        let active_errors: Vec<_> = preview_val
            .issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .filter(|i| card_id.as_deref().is_none_or(|id| i.card_id == id) || i.code == "CIRCULAR_DEPENDENCY")
            .collect();
        let active_warnings: Vec<_> = preview_val
            .issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Warning)
            .filter(|i| card_id.as_deref().is_some_and(|id| i.card_id == id))
            .collect();

        let active_redlinks: Vec<String> = match &self.controller.editor {
            EditorTarget::Concept(buf) => {
                let mut refs = extract_bracket_links(&buf.card.definition);
                for ex in &buf.card.examples {
                    refs.extend(extract_bracket_links(&ex.content));
                    refs.extend(extract_bracket_links(&ex.reason));
                }
                refs.into_iter()
                    .filter(|term| preview_dag.red_links.iter().any(|r| &r.term == term))
                    .collect()
            }
            _ => Vec::new(),
        };

        div()
            .w(px(width))
            .flex_none()
            .h_full()
            .bg(color(HEX_PANEL))
            .border_l_1()
            .border_color(color(HEX_BORDER))
            .flex()
            .flex_col()
            // Header
            .child(
                div()
                    .p_3()
                    .border_b_1()
                    .border_color(color(HEX_BORDER))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(FONT_HEADLINE)
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(HEX_PRIMARY))
                                    .truncate()
                                    .child(header_title),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(if is_dirty {
                                        color(HEX_WARNING)
                                    } else {
                                        color(HEX_ANCHOR)
                                    })
                                    .child(
                                        Icon::new(IconName::CloudCheck)
                                            .size(IconSize::Xs)
                                            .color(if is_dirty {
                                                color(HEX_WARNING)
                                            } else {
                                                color(HEX_ANCHOR)
                                            }),
                                    )
                                    .child(if is_dirty { "有未保存编辑" } else { "已同步" }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(self.render_card_type_selector(cx))
                            .child(
                                SegmentedControl::new("editor-mode-switch", editor_mode_to_str(mode))
                                    .size(ControlSize::Sm)
                                    .segment("form", "引导表单", None)
                                    .segment("markdown", "源码 (MD)", None)
                                    .segment("diff", "草稿对比", None)
                                    .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                                        let next = match val.as_ref() {
                                            "markdown" => EditorMode::Markdown,
                                            "diff" => EditorMode::Diff,
                                            _ => EditorMode::Form,
                                        };
                                        this.controller.set_editor_mode(next);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Scrollable Editor Body
            .child(
                div()
                    .id("right-editor-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when_some(parse_err, |d, err| {
                        d.child(Alert::new("md-parse-error", Severity::Danger, "Markdown 解析失败").body(err))
                    })
                    .child(match mode {
                        EditorMode::Form => self.render_editor_form(window, cx).into_any_element(),
                        EditorMode::Markdown => self.render_editor_markdown(window, cx).into_any_element(),
                        EditorMode::Diff => self.render_editor_diff(cx).into_any_element(),
                    }),
            )
            // Docked bottom QA + Save/Submit bar
            .child(
                div()
                    .p_3()
                    .border_t_1()
                    .border_color(color(HEX_BORDER))
                    .bg(color(0xf8fafc))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            // Cycle status row
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .bg(if cycle_ok {
                                        color(HEX_ANCHOR_TINT)
                                    } else {
                                        color(HEX_ERROR_TINT)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(if cycle_ok {
                                        color(HEX_ANCHOR)
                                    } else {
                                        color(HEX_ERROR)
                                    })
                                    .child(if cycle_ok {
                                        "拓扑无环校验：通过".to_string()
                                    } else {
                                        format!(
                                            "闭环阻断：{}",
                                            preview_dag
                                                .cycles
                                                .first()
                                                .map(|c| c.path_display.as_str())
                                                .unwrap_or("存在循环依赖")
                                        )
                                    })
                                    .child(if cycle_ok { "O(V+E)" } else { "已阻止" }),
                            )
                            // Required fields & style row
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.0))
                                    .bg(if !active_errors.is_empty() {
                                        color(HEX_ERROR_TINT)
                                    } else if !active_warnings.is_empty() {
                                        color(HEX_WARNING_TINT)
                                    } else {
                                        color(HEX_ANCHOR_TINT)
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(if !active_errors.is_empty() {
                                        color(HEX_ERROR)
                                    } else if !active_warnings.is_empty() {
                                        color(HEX_WARNING)
                                    } else {
                                        color(HEX_ANCHOR)
                                    })
                                    .child(if let Some(first_err) = active_errors.first() {
                                        format!("缺失/阻断：{}", first_err.message)
                                    } else if let Some(first_warn) = active_warnings.first() {
                                        format!("风格建议：{}", first_warn.message)
                                    } else {
                                        "必填结构与风格校验：就绪".to_string()
                                    }),
                            )
                            // Active red-links row
                            .when(!active_redlinks.is_empty(), |col| {
                                let first_term = active_redlinks[0].clone();
                                col.child(
                                    div()
                                        .px_2()
                                        .py_1()
                                        .rounded(px(4.0))
                                        .bg(color(HEX_WARNING_TINT))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .font_family(FONT_MONO)
                                        .text_xs()
                                        .text_color(color(HEX_WARNING))
                                        .child(format!(
                                            "新增红链：{}",
                                            active_redlinks
                                                .iter()
                                                .map(|t| format!("[[{t}]]"))
                                                .collect::<Vec<_>>()
                                                .join(" ")
                                        ))
                                        .child(
                                            Button::new("claim-inline-redlink", "快速认领")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ControlSize::Sm)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    if this.controller.editor.is_dirty() {
                                                        if let Err(err) =
                                                            this.controller.save_active_draft()
                                                        {
                                                            this.toast(
                                                                format!(
                                                                    "无法认领红链，请先修复当前卡片：{err}"
                                                                ),
                                                                Severity::Danger,
                                                                cx,
                                                            );
                                                            cx.notify();
                                                            return;
                                                        }
                                                    }
                                                    match this
                                                        .controller
                                                        .claim_redlink_and_focus(&first_term)
                                                    {
                                                        Ok(c) => {
                                                            this.sync_all_editor_inputs(cx);
                                                            this.rebuild_dynamic_inputs(window, cx);
                                                            this.toast(
                                                                format!("已认领红链「{}」", c.title),
                                                                Severity::Info,
                                                                cx,
                                                            );
                                                        }
                                                        Err(e) => {
                                                            this.toast(e.to_string(), Severity::Danger, cx);
                                                        }
                                                    }
                                                    cx.notify();
                                                })),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("btn-save-draft", "保存草稿")
                                    .variant(ButtonVariant::Outline)
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Save)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.controller.save_active_draft() {
                                            Ok(()) => this.toast(
                                                "草稿已写入本地工作区。",
                                                Severity::Success,
                                                cx,
                                            ),
                                            Err(e) => {
                                                this.toast(e.to_string(), Severity::Danger, cx);
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("btn-submit-review", "校验并保存提交")
                                    .variant(ButtonVariant::Primary)
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Check)
                                    .disabled(!cycle_ok || !preview_val.can_submit)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        match this.controller.submit_active_card_check() {
                                            Ok(()) => {
                                                this.sync_pr_inputs_from_store(cx);
                                                this.show_pr_modal = true;
                                                this.toast(
                                                    "本地校验通过，可发起自动 PR。",
                                                    Severity::Success,
                                                    cx,
                                                );
                                            }
                                            Err(e) => {
                                                this.toast(e.to_string(), Severity::Danger, cx);
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn render_card_type_selector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.controller.editor {
            EditorTarget::Concept(buf) => {
                let selected = match buf.card.status {
                    ConceptStatus::Active => "active",
                    ConceptStatus::Anchor => "anchor",
                };
                Select::new(
                    "concept-status-select",
                    [
                        Choice::new("active", "Active · 定义概念"),
                        Choice::new("anchor", "Anchor · L0 观测锚点"),
                    ],
                )
                .selected(selected)
                .size(ControlSize::Sm)
                .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                    let next = if val.as_ref() == "anchor" {
                        ConceptStatus::Anchor
                    } else {
                        ConceptStatus::Active
                    };
                    this.controller.update_concept_form(|b| b.set_status(next));
                    this.sync_markdown_field_only(cx);
                    cx.notify();
                }))
                .into_any_element()
            }
            EditorTarget::Logic(buf) => Select::new("logic-category-select", logic_type_choices())
                .selected(buf.card.category.as_str())
                .size(ControlSize::Sm)
                .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                    if let Some(cat) = LogicType::from_str_lossy(val.as_ref()) {
                        this.controller.update_logic_form(|b| b.set_category(cat));
                        this.sync_markdown_field_only(cx);
                        cx.notify();
                    }
                }))
                .into_any_element(),
            EditorTarget::None => div().into_any_element(),
        }
    }

    fn render_editor_form(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.controller.editor {
            EditorTarget::None => div()
                .p_4()
                .text_xs()
                .text_color(color(HEX_TEXT_SECONDARY))
                .child("请在左侧目录或画布中选择一张概念或逻辑卡片进行编辑。")
                .into_any_element(),
            EditorTarget::Concept(buf) => {
                let dep_count = extract_bracket_links(&buf.card.definition).len();
                let is_anchor = buf.card.status == ConceptStatus::Anchor;

                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    // Title + Aliases
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(section_label("卡片名称与别名", Some(format!("ID: {}", buf.card.id))))
                            .child(Input::new(&self.concept_title_input).size(ControlSize::Sm))
                            .child(Input::new(&self.concept_aliases_input).size(ControlSize::Sm)),
                    )
                    // Anchor Criterion if Anchor
                    .when(is_anchor, |col| {
                        col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .p_2()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(color(0x9ad1cb))
                                .bg(color(HEX_ANCHOR_TINT))
                                .child(section_label("L0 可观测判据（Anchor 必填）", None))
                                .child(self.wrap_with_bracket_suggestions(
                                    "anchor-bracket-suggest",
                                    &self.concept_anchor_input,
                                    Input::new(&self.concept_anchor_input).size(ControlSize::Sm),
                                    window,
                                    cx,
                                )),
                        )
                    })
                    // 1. Prose Definition with [[ autocomplete
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(section_label(
                                "1. 直白定义 (Prose Definition)",
                                Some(format!("已解析 {dep_count} 个依赖")),
                            ))
                            .child(self.wrap_with_bracket_suggestions(
                                "def-bracket-suggest",
                                &self.concept_definition_input,
                                Input::new(&self.concept_definition_input).size(ControlSize::Sm),
                                window,
                                cx,
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(0x64748b))
                                    .child("键入 [[ 触发库内词条与红链补全；禁止空洞比喻与口号。"),
                            ),
                    )
                    // 2. Boundary Examples
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(section_label(
                                "2. 边界约束与反例证明",
                                Some(format!("{} 条", buf.card.examples.len())),
                            ))
                            .children(buf.card.examples.iter().enumerate().map(|(idx, ex)| {
                                let row = self.example_inputs.get(idx);
                                let kind_val = match ex.kind {
                                    ExampleKind::Positive => "positive",
                                    ExampleKind::Negative => "negative",
                                };
                                div()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(color(HEX_BORDER))
                                    .bg(color(0xf8fafc))
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                Select::new(
                                                    ("ex-kind", idx),
                                                    example_kind_choices(),
                                                )
                                                .selected(kind_val)
                                                .size(ControlSize::Sm)
                                                .on_change(cx.listener(move |this, val: &gpui::SharedString, _, cx| {
                                                    let next_kind = if val.as_ref() == "positive" {
                                                        ExampleKind::Positive
                                                    } else {
                                                        ExampleKind::Negative
                                                    };
                                                    this.controller.update_concept_form(|b| {
                                                        if let Some(item) = b.card.examples.get_mut(idx) {
                                                            item.kind = next_kind;
                                                            b.sync_from_form();
                                                        }
                                                    });
                                                    this.sync_markdown_field_only(cx);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                IconButton::new(("ex-del", idx), IconName::X)
                                                    .variant(ButtonVariant::Ghost)
                                                    .size(ControlSize::Sm)
                                                    .tooltip("删除边界示例")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.controller.update_concept_form(|b| {
                                                            b.remove_example(idx);
                                                        });
                                                        this.sync_markdown_field_only(cx);
                                                        this.rebuild_dynamic_inputs(window, cx);
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .when_some(row, |card_div, r| {
                                        card_div
                                            .child(self.wrap_with_bracket_suggestions(
                                                ("ex-content-bracket-suggest", idx),
                                                &r.content,
                                                Input::new(&r.content).size(ControlSize::Sm),
                                                window,
                                                cx,
                                            ))
                                            .child(self.wrap_with_bracket_suggestions(
                                                ("ex-reason-bracket-suggest", idx),
                                                &r.reason,
                                                Input::new(&r.reason).size(ControlSize::Sm),
                                                window,
                                                cx,
                                            ))
                                    })
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        Button::new("btn-add-neg-example", "添加反例")
                                            .variant(ButtonVariant::Outline)
                                            .size(ControlSize::Sm)
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.controller.update_concept_form(|b| {
                                                    b.add_example(ExampleKind::Negative);
                                                });
                                                this.sync_markdown_field_only(cx);
                                                this.rebuild_dynamic_inputs(window, cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("btn-add-pos-example", "添加正例")
                                            .variant(ButtonVariant::Outline)
                                            .size(ControlSize::Sm)
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.controller.update_concept_form(|b| {
                                                    b.add_example(ExampleKind::Positive);
                                                });
                                                this.sync_markdown_field_only(cx);
                                                this.rebuild_dynamic_inputs(window, cx);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    // 3. Multi-turn Dialogue Branches
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(section_label(
                                "3. 追问多轮推演对话分支",
                                Some(format!("{} 个分支", buf.card.dialogues.len())),
                            ))
                            .children(buf.card.dialogues.iter().enumerate().map(|(b_idx, branch)| {
                                let br_inputs = self.dialogue_inputs.get(b_idx);
                                div()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(color(HEX_BORDER))
                                    .bg(color(0xf8fafc))
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_1p5()
                                            .child(
                                                Select::new(
                                                    ("dlg-type", b_idx),
                                                    dialogue_type_choices(),
                                                )
                                                .selected(branch.branch_type.as_str())
                                                .size(ControlSize::Sm)
                                                .on_change(cx.listener(move |this, val: &gpui::SharedString, _, cx| {
                                                    if let Some(dt) =
                                                        DialogueType::from_str_lossy(val.as_ref())
                                                    {
                                                        this.controller.update_concept_form(|b| {
                                                            if let Some(br) =
                                                                b.card.dialogues.get_mut(b_idx)
                                                            {
                                                                br.branch_type = dt;
                                                                b.sync_from_form();
                                                            }
                                                        });
                                                        this.sync_markdown_field_only(cx);
                                                        cx.notify();
                                                    }
                                                })),
                                            )
                                            .child(
                                                IconButton::new(("dlg-del", b_idx), IconName::X)
                                                    .variant(ButtonVariant::Ghost)
                                                    .size(ControlSize::Sm)
                                                    .tooltip("删除对话分支")
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.controller.update_concept_form(|b| {
                                                            b.remove_dialogue_branch(b_idx);
                                                        });
                                                        this.sync_markdown_field_only(cx);
                                                        this.rebuild_dynamic_inputs(window, cx);
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .when_some(br_inputs, |d, bi| {
                                        d.child(Input::new(&bi.title).size(ControlSize::Sm)).children(
                                            branch.turns.iter().enumerate().map(|(t_idx, turn)| {
                                                let turn_input = bi.turns.get(t_idx);
                                                let next_role = match turn.role {
                                                    DialogueRole::User => DialogueRole::Assistant,
                                                    DialogueRole::Assistant => DialogueRole::User,
                                                };
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_1()
                                                    .pl_2()
                                                    .border_l_2()
                                                    .border_color(match turn.role {
                                                        DialogueRole::User => color(HEX_PRIMARY),
                                                        DialogueRole::Assistant => color(HEX_ANCHOR),
                                                    })
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .child(
                                                                Button::new(
                                                                    ("turn-role", b_idx * 100 + t_idx),
                                                                    dialogue_role_label(turn.role),
                                                                )
                                                                .variant(ButtonVariant::Ghost)
                                                                .size(ControlSize::Sm)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.controller.update_concept_form(|b| {
                                                                            if let Some(br) = b.card.dialogues.get_mut(b_idx)
                                                                                && let Some(t) = br.turns.get_mut(t_idx)
                                                                            {
                                                                                t.role = next_role;
                                                                                b.sync_from_form();
                                                                            }
                                                                        });
                                                                        this.sync_markdown_field_only(cx);
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            )
                                                            .child(
                                                                IconButton::new(
                                                                    ("turn-del", b_idx * 100 + t_idx),
                                                                    IconName::Minus,
                                                                )
                                                                .variant(ButtonVariant::Ghost)
                                                                .size(ControlSize::Sm)
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.controller.update_concept_form(|b| {
                                                                            b.remove_dialogue_turn(b_idx, t_idx);
                                                                        });
                                                                        this.sync_markdown_field_only(cx);
                                                                        this.rebuild_dynamic_inputs(window, cx);
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                            ),
                                                    )
                                                    .when_some(turn_input, |td, inp| {
                                                        td.child(self.wrap_with_bracket_suggestions(
                                                            (
                                                                "dlg-turn-bracket-suggest",
                                                                b_idx * 100 + t_idx,
                                                            ),
                                                            inp,
                                                            Input::new(inp).size(ControlSize::Sm),
                                                            window,
                                                            cx,
                                                        ))
                                                    })
                                            }),
                                        )
                                    })
                                    .child(
                                        Button::new(("dlg-add-turn", b_idx), "追加一轮对话")
                                            .variant(ButtonVariant::Ghost)
                                            .size(ControlSize::Sm)
                                            .icon(IconName::Plus)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.controller.update_concept_form(|b| {
                                                    let next_role = b
                                                        .card
                                                        .dialogues
                                                        .get(b_idx)
                                                        .and_then(|br| br.turns.last())
                                                        .map(|t| match t.role {
                                                            DialogueRole::User => {
                                                                DialogueRole::Assistant
                                                            }
                                                            DialogueRole::Assistant => {
                                                                DialogueRole::User
                                                            }
                                                        })
                                                        .unwrap_or(DialogueRole::User);
                                                    b.add_dialogue_turn(b_idx, next_role);
                                                });
                                                this.sync_markdown_field_only(cx);
                                                this.rebuild_dynamic_inputs(window, cx);
                                                cx.notify();
                                            })),
                                    )
                            }))
                            .child(
                                Button::new("btn-add-dialogue-branch", "添加推演对话分支")
                                    .variant(ButtonVariant::Outline)
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Plus)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.controller.update_concept_form(|b| {
                                            b.add_dialogue_branch(DialogueType::RecursiveUnpacking);
                                        });
                                        this.sync_markdown_field_only(cx);
                                        this.rebuild_dynamic_inputs(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            EditorTarget::Logic(buf) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(section_label("逻辑卡片标题与关联概念", Some(format!("ID: {}", buf.card.id))))
                        .child(Input::new(&self.logic_title_input).size(ControlSize::Sm))
                        .child(Input::new(&self.logic_related_input).size(ControlSize::Sm)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(section_label("1. 推理前提 (Premise)", None))
                        .child(self.wrap_with_bracket_suggestions(
                            "logic-premise-bracket-suggest",
                            &self.logic_premise_input,
                            Input::new(&self.logic_premise_input).size(ControlSize::Sm),
                            window,
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(section_label(
                            "2. 显式分步推导过程 (至少 2 步)",
                            Some(format!("{} 步", buf.card.steps.len())),
                        ))
                        .children(self.logic_step_inputs.iter().enumerate().map(|(idx, inp)| {
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .font_family(FONT_MONO)
                                        .text_xs()
                                        .text_color(color(HEX_PRIMARY))
                                        .child(format!("{}.", idx + 1)),
                                )
                                .child(div().flex_1().child(self.wrap_with_bracket_suggestions(
                                    ("logic-step-bracket-suggest", idx),
                                    inp,
                                    Input::new(inp).size(ControlSize::Sm),
                                    window,
                                    cx,
                                )))
                                .child(
                                    IconButton::new(("logic-step-del", idx), IconName::X)
                                        .variant(ButtonVariant::Ghost)
                                        .size(ControlSize::Sm)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.controller.update_logic_form(|b| {
                                                b.remove_step(idx);
                                            });
                                            this.sync_markdown_field_only(cx);
                                            this.rebuild_dynamic_inputs(window, cx);
                                            cx.notify();
                                        })),
                                )
                        }))
                        .child(
                            Button::new("btn-add-logic-step", "添加推导步骤")
                                .variant(ButtonVariant::Outline)
                                .size(ControlSize::Sm)
                                .icon(IconName::Plus)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.controller.update_logic_form(|b| b.add_step());
                                    this.sync_markdown_field_only(cx);
                                    this.rebuild_dynamic_inputs(window, cx);
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(section_label("3. 推导结论 (Conclusion)", None))
                        .child(self.wrap_with_bracket_suggestions(
                            "logic-conclusion-bracket-suggest",
                            &self.logic_conclusion_input,
                            Input::new(&self.logic_conclusion_input).size(ControlSize::Sm),
                            window,
                            cx,
                        )),
                )
                .into_any_element(),
        }
    }

    fn render_editor_markdown(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(color(HEX_TEXT_SECONDARY))
                    .child("源码与引导表单双向实时同步；若 YAML 头信息格式有误，会保留原表单内容并提示修复。"),
            )
            .child(self.wrap_with_bracket_suggestions(
                "md-bracket-suggest",
                &self.markdown_input,
                Input::new(&self.markdown_input).size(ControlSize::Sm),
                window,
                cx,
            ))
    }

    fn render_editor_diff(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let all_changes = self.controller.draft_changes();
        let active_diff = self.controller.active_diff_texts();
        let active_info = match &self.controller.editor {
            EditorTarget::Concept(b) => Some((CardType::Concept, b.card.id.clone())),
            EditorTarget::Logic(b) => Some((CardType::Logic, b.card.id.clone())),
            EditorTarget::None => None,
        };

        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_xs()
                            .text_color(color(HEX_TEXT_SECONDARY))
                            .child(format!("工作区本地草稿变更：{} 个文件", all_changes.len())),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .when_some(active_info, |d, (ctype, cid)| {
                                d.child(
                                    Button::new("btn-revert-one", "撤销当前卡片")
                                        .variant(ButtonVariant::Outline)
                                        .size(ControlSize::Sm)
                                        .icon(IconName::RotateCcw)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            match this.controller.revert_card(ctype, &cid) {
                                                Ok(()) => {
                                                    this.sync_all_editor_inputs(cx);
                                                    this.rebuild_dynamic_inputs(window, cx);
                                                    this.toast(
                                                        "已撤销当前卡片草稿改动。",
                                                        Severity::Info,
                                                        cx,
                                                    );
                                                }
                                                Err(e) => {
                                                    this.toast(e.to_string(), Severity::Danger, cx);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(!all_changes.is_empty(), |d| {
                                d.child(
                                    Button::new("btn-revert-all", "全部撤销")
                                        .variant(ButtonVariant::Danger)
                                        .size(ControlSize::Sm)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            match this.controller.revert_all() {
                                                Ok(()) => {
                                                    this.sync_all_editor_inputs(cx);
                                                    this.rebuild_dynamic_inputs(window, cx);
                                                    this.toast(
                                                        "已撤销全部本地草稿改动。",
                                                        Severity::Info,
                                                        cx,
                                                    );
                                                }
                                                Err(e) => {
                                                    this.toast(e.to_string(), Severity::Danger, cx);
                                                }
                                            }
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
            .child(match active_diff {
                Some((path, before, after)) if before.trim() != after.trim() => div()
                    .h(px(340.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(color(HEX_BORDER))
                    .overflow_hidden()
                    .child(
                        DiffViewer::new("active-card-diff", path, &before, &after)
                            .layout(DiffLayout::Unified),
                    )
                    .into_any_element(),
                _ => div()
                    .p_3()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(color(HEX_BORDER))
                    .bg(color(0xf8fafc))
                    .text_xs()
                    .text_color(color(HEX_TEXT_SECONDARY))
                    .child("当前选中卡片与基线快照一致，暂无未提交行级差异。")
                    .into_any_element(),
            })
            .when(!all_changes.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(section_label("全部待提交草稿文件", None))
                        .children(all_changes.into_iter().map(|ch| {
                            div()
                                .px_2()
                                .py_1()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(color(HEX_BORDER))
                                .bg(color(0xf8fafc))
                                .flex()
                                .items_center()
                                .justify_between()
                                .font_family(FONT_MONO)
                                .text_xs()
                                .child(ch.path)
                                .child(
                                    div()
                                        .text_color(color(HEX_PRIMARY))
                                        .child(format!("{:?}", ch.action)),
                                )
                        })),
                )
            })
    }
}

fn section_label(title: &str, right_note: Option<String>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(color(HEX_TEXT_PRIMARY))
                .child(title.to_string()),
        )
        .when_some(right_note, |d, note| {
            d.child(
                div()
                    .font_family(FONT_MONO)
                    .text_xs()
                    .text_color(color(0x64748b))
                    .child(note),
            )
        })
}
