use super::WorldTreeWorkbench;
use crate::controller::SidebarTab;
use crate::theme::{
    FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_BORDER, HEX_ERROR, HEX_ERROR_TINT, HEX_PANEL,
    HEX_PRIMARY, HEX_PRIMARY_TINT, HEX_SURFACE_HIGH, HEX_TEXT_PRIMARY, HEX_TEXT_SECONDARY, color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant, SegmentedControl};
use ely_gpui_component::forms::Input;
use ely_gpui_component::primitives::{Icon, IconName, Severity};
use ely_gpui_component::theme::{ControlSize, IconSize};
use gpui::{Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::collections::HashSet;
use worldtree_core::{CardType, ConceptStatus};

impl WorldTreeWorkbench {
    pub fn render_left_explorer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let concepts = self.controller.store.concepts();
        let logic_cards = self.controller.store.logic_cards();
        let dag = &self.controller.preview_dag;
        let changes = self.controller.draft_changes();
        let dirty_concept_ids: HashSet<String> = changes
            .iter()
            .filter(|c| c.card_type == CardType::Concept)
            .map(|c| c.card_id.clone())
            .collect();
        let dirty_logic_ids: HashSet<String> = changes
            .iter()
            .filter(|c| c.card_type == CardType::Logic)
            .map(|c| c.card_id.clone())
            .collect();

        let redlink_count = dag.red_links.len();
        let draft_count = changes.len();
        let q = self.controller.search_query.trim().to_lowercase();
        let focus_id = self.controller.focus_id.as_deref();
        let active_logic_id = match &self.controller.editor {
            crate::editor_sync::EditorTarget::Logic(b) => Some(b.card.id.as_str()),
            _ => None,
        };

        let mut list_items: Vec<gpui::AnyElement> = Vec::new();
        match self.controller.sidebar_tab {
            SidebarTab::Concepts => {
                if !self.controller.filter_redlinks_only {
                    let mut sorted_concepts: Vec<_> = concepts.iter().collect();
                    sorted_concepts.sort_by(|a, b| {
                        let da = dag.nodes.get(&a.id).map(|n| n.depth).unwrap_or(0);
                        let db = dag.nodes.get(&b.id).map(|n| n.depth).unwrap_or(0);
                        db.cmp(&da).then_with(|| a.title.cmp(&b.title))
                    });

                    for card in sorted_concepts {
                        if self.controller.filter_drafts_only && !dirty_concept_ids.contains(&card.id)
                        {
                            continue;
                        }
                        if !q.is_empty()
                            && !card.title.to_lowercase().contains(&q)
                            && !card.id.to_lowercase().contains(&q)
                            && !card.definition.to_lowercase().contains(&q)
                        {
                            continue;
                        }
                        let node = dag.nodes.get(&card.id);
                        let depth = node.map(|n| n.depth).unwrap_or(0);
                        let in_deg = node.map(|n| n.dependencies.len()).unwrap_or(0);
                        let out_deg = node.map(|n| n.dependents.len()).unwrap_or(0);
                        let in_cycle = node.is_some_and(|n| n.in_cycle);
                        let is_anchor = card.status == ConceptStatus::Anchor;
                        let is_focused = focus_id == Some(card.id.as_str());
                        let is_dirty = dirty_concept_ids.contains(&card.id);
                        let cid = card.id.clone();

                        let bg = if in_cycle {
                            color(HEX_ERROR_TINT)
                        } else if is_focused {
                            color(HEX_SURFACE_HIGH)
                        } else if is_anchor {
                            color(HEX_ANCHOR_TINT)
                        } else {
                            color(HEX_PANEL)
                        };
                        let border_c = if in_cycle {
                            color(HEX_ERROR)
                        } else if is_focused {
                            color(HEX_PRIMARY)
                        } else if is_anchor {
                            color(0x9ad1cb)
                        } else {
                            color(HEX_BORDER)
                        };

                        let level_badge = if is_anchor {
                            "L0 观测锚点".to_string()
                        } else if depth == 1 {
                            "L1 基础".to_string()
                        } else {
                            format!("L{depth} 复合")
                        };

                        list_items.push(
                            div()
                                .id(gpui::SharedString::from(format!("explorer-concept-{}", card.id)))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_2()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(border_c)
                                .bg(bg)
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.controller.select_concept(&cid);
                                    this.sync_all_editor_inputs(cx);
                                    this.rebuild_dynamic_inputs(window, cx);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .min_w_0()
                                                .when(is_anchor, |d| {
                                                    d.child(
                                                        Icon::new(IconName::Pin)
                                                            .size(IconSize::Xs)
                                                            .color(color(HEX_ANCHOR)),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if in_cycle {
                                                            color(HEX_ERROR)
                                                        } else if is_anchor {
                                                            color(HEX_ANCHOR)
                                                        } else {
                                                            color(HEX_PRIMARY)
                                                        })
                                                        .truncate()
                                                        .child(card.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .px_1()
                                                        .rounded(px(3.0))
                                                        .bg(if is_anchor {
                                                            color(0xb5ede7)
                                                        } else {
                                                            color(HEX_PRIMARY_TINT)
                                                        })
                                                        .font_family(FONT_MONO)
                                                        .text_xs()
                                                        .text_color(if is_anchor {
                                                            color(HEX_ANCHOR)
                                                        } else {
                                                            color(HEX_PRIMARY)
                                                        })
                                                        .child(level_badge),
                                                ),
                                        )
                                        .when(is_dirty, |d| {
                                            d.child(
                                                div()
                                                    .w(px(7.0))
                                                    .h(px(7.0))
                                                    .rounded_full()
                                                    .bg(color(0xd97706)),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(color(HEX_TEXT_SECONDARY))
                                        .truncate()
                                        .child(if card.definition.trim().is_empty() {
                                            "待补全直白定义...".to_string()
                                        } else {
                                            card.definition.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .font_family(FONT_MONO)
                                        .text_xs()
                                        .text_color(color(0x64748b))
                                        .child(format!("{in_deg}入 / {out_deg}出"))
                                        .when(is_focused, |d| {
                                            d.child(
                                                div()
                                                    .text_color(color(HEX_ANCHOR))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child("当前聚焦"),
                                            )
                                        }),
                                )
                                .into_any_element(),
                        );
                    }
                }

                if !self.controller.filter_drafts_only {
                    for red in &dag.red_links {
                        if !q.is_empty() && !red.term.to_lowercase().contains(&q) {
                            continue;
                        }
                        let term_click = red.term.clone();
                        list_items.push(
                            div()
                                .id(gpui::SharedString::from(format!("explorer-redlink-{}", red.node_id)))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .p_2()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(color(0xfda4af))
                                .bg(color(HEX_ERROR_TINT))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    match this.controller.claim_redlink_and_focus(&term_click) {
                                        Ok(card) => {
                                            this.sync_all_editor_inputs(cx);
                                            this.rebuild_dynamic_inputs(window, cx);
                                            this.toast(
                                                format!("已认领红链「{}」并创建草稿", card.title),
                                                Severity::Info,
                                                cx,
                                            );
                                        }
                                        Err(e) => this.toast(e.to_string(), Severity::Danger, cx),
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .child(
                                                    Icon::new(IconName::Link)
                                                        .size(IconSize::Xs)
                                                        .color(color(HEX_ERROR)),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(color(HEX_ERROR))
                                                        .child(red.term.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .px_1()
                                                .rounded(px(3.0))
                                                .bg(color(HEX_ERROR))
                                                .font_family(FONT_MONO)
                                                .text_xs()
                                                .text_color(color(0xffffff))
                                                .child(format!("红链 ×{}", red.citation_count)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(color(0x9f1239))
                                        .child("点击快速认领并创建概念卡片"),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }
            SidebarTab::Logic => {
                for card in logic_cards {
                    if self.controller.filter_drafts_only && !dirty_logic_ids.contains(&card.id) {
                        continue;
                    }
                    if !q.is_empty()
                        && !card.title.to_lowercase().contains(&q)
                        && !card.id.to_lowercase().contains(&q)
                        && !card.premise.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let is_selected = active_logic_id == Some(card.id.as_str());
                    let is_dirty = dirty_logic_ids.contains(&card.id);
                    let lid = card.id.clone();

                    list_items.push(
                        div()
                            .id(gpui::SharedString::from(format!("explorer-logic-{}", card.id)))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_2()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(if is_selected {
                                color(HEX_PRIMARY)
                            } else {
                                color(HEX_BORDER)
                            })
                            .bg(if is_selected {
                                color(HEX_SURFACE_HIGH)
                            } else {
                                color(HEX_PANEL)
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.controller.select_logic(&lid);
                                this.sync_all_editor_inputs(cx);
                                this.rebuild_dynamic_inputs(window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(HEX_TEXT_PRIMARY))
                                            .truncate()
                                            .child(card.title.clone()),
                                    )
                                    .when(is_dirty, |d| {
                                        d.child(
                                            div()
                                                .w(px(7.0))
                                                .h(px(7.0))
                                                .rounded_full()
                                                .bg(color(0xd97706)),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(color(HEX_PRIMARY))
                                    .child(card.category.label())
                                    .child(format!("{} 步", card.steps.len())),
                            )
                            .into_any_element(),
                    );
                }
            }
        }

        div()
            .w(px(self.controller.config.left_sidebar_width))
            .flex_none()
            .h_full()
            .bg(color(HEX_PANEL))
            .border_r_1()
            .border_color(color(HEX_BORDER))
            .flex()
            .flex_col()
            // Explorer header
            .child(
                div()
                    .p_2p5()
                    .border_b_1()
                    .border_color(color(HEX_BORDER))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        Input::new(&self.sidebar_filter_input)
                            .size(ControlSize::Sm)
                            .prefix(Icon::new(IconName::Search))
                            .clearable(),
                    )
                    .child(
                        SegmentedControl::new(
                            "sidebar-tab-switch",
                            match self.controller.sidebar_tab {
                                SidebarTab::Concepts => "concepts",
                                SidebarTab::Logic => "logic",
                            },
                        )
                        .size(ControlSize::Sm)
                        .segment("concepts", format!("概念卡片 [{}]", concepts.len()), None)
                        .segment("logic", format!("逻辑推理 [{}]", logic_cards.len()), None)
                        .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                            this.controller.sidebar_tab = match val.as_ref() {
                                "logic" => {
                                    this.controller.filter_redlinks_only = false;
                                    SidebarTab::Logic
                                }
                                _ => SidebarTab::Concepts,
                            };
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .when(self.controller.sidebar_tab == SidebarTab::Concepts, |d| {
                                        d.child(
                                            div()
                                                .id("pill-redlink-filter")
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(12.0))
                                                .border_1()
                                                .border_color(if self.controller.filter_redlinks_only {
                                                    color(HEX_ERROR)
                                                } else {
                                                    color(0xfecdd3)
                                                })
                                                .bg(if self.controller.filter_redlinks_only {
                                                    color(HEX_ERROR)
                                                } else {
                                                    color(HEX_ERROR_TINT)
                                                })
                                                .text_color(if self.controller.filter_redlinks_only {
                                                    color(0xffffff)
                                                } else {
                                                    color(HEX_ERROR)
                                                })
                                                .font_family(FONT_MONO)
                                                .text_xs()
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.controller.filter_redlinks_only =
                                                        !this.controller.filter_redlinks_only;
                                                    if this.controller.filter_redlinks_only {
                                                        this.controller.filter_drafts_only = false;
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(format!("红链 {redlink_count}")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("pill-draft-filter")
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(12.0))
                                            .border_1()
                                            .border_color(if self.controller.filter_drafts_only {
                                                color(HEX_PRIMARY)
                                            } else {
                                                color(0xc7d2fe)
                                            })
                                            .bg(if self.controller.filter_drafts_only {
                                                color(HEX_PRIMARY)
                                            } else {
                                                color(HEX_PRIMARY_TINT)
                                            })
                                            .text_color(if self.controller.filter_drafts_only {
                                                color(0xffffff)
                                            } else {
                                                color(HEX_PRIMARY)
                                            })
                                            .font_family(FONT_MONO)
                                            .text_xs()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.controller.filter_drafts_only =
                                                    !this.controller.filter_drafts_only;
                                                if this.controller.filter_drafts_only {
                                                    this.controller.filter_redlinks_only = false;
                                                }
                                                cx.notify();
                                            }))
                                            .child(format!("草稿 {draft_count}")),
                                    ),
                            )
                            .child(
                                Button::new("btn-new-entity", "新建")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ControlSize::Sm)
                                    .icon(IconName::Plus)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        match this.controller.sidebar_tab {
                                            SidebarTab::Concepts => {
                                                this.controller.new_concept("新概念词条");
                                            }
                                            SidebarTab::Logic => {
                                                this.controller.new_logic("新逻辑推演");
                                            }
                                        }
                                        this.sync_all_editor_inputs(cx);
                                        this.rebuild_dynamic_inputs(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            // Entity list
            .child(
                div()
                    .id("left-explorer-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .children(list_items),
            )
            // Footer stats
            .child(
                div()
                    .px_2p5()
                    .py_2()
                    .border_t_1()
                    .border_color(color(HEX_BORDER))
                    .bg(color(0xf8fafc))
                    .flex()
                    .items_center()
                    .justify_between()
                    .font_family(FONT_MONO)
                    .text_xs()
                    .text_color(color(HEX_TEXT_SECONDARY))
                    .child(format!(
                        "{} 实体 · {} 边",
                        concepts.len(),
                        dag.edges.len()
                    ))
                    .child(
                        div()
                            .text_color(color(HEX_PRIMARY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("深度 L{}", dag.max_depth)),
                    ),
            )
    }
}
