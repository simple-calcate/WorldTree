use super::{WorldTreeWorkbench, view_mode_to_str};
use crate::config::GraphViewMode;
use crate::theme::{
    FONT_HEADLINE, FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_BORDER, HEX_ERROR, HEX_ERROR_TINT,
    HEX_PANEL, HEX_PRIMARY_DEEP, HEX_TEXT_SECONDARY, color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant, SegmentedControl};
use ely_gpui_component::primitives::{Icon, IconName};
use ely_gpui_component::theme::{ControlSize, IconSize};
use gpui::{Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div, prelude::*, px};

impl WorldTreeWorkbench {
    pub fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cycle_count = self.controller.preview_dag.cycles.len();
        let err_count = self.controller.preview_validation.error_count;
        let node_count = self.controller.store.concepts().len();
        let draft_count = self.controller.draft_changes().len();
        let ws_name = self
            .controller
            .store
            .root_dir()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();

        let status_ok = cycle_count == 0 && err_count == 0;
        let status_label = if cycle_count > 0 {
            format!("检测到 {cycle_count} 处闭环 · 阻止提交")
        } else if err_count > 0 {
            format!("{err_count} 个校验错误 · 待修复")
        } else {
            format!("无环校验通过 · {node_count} 节点")
        };

        let pr_cta_label = if draft_count > 0 {
            format!("一键提交贡献 ({draft_count})")
        } else {
            "一键提交贡献".to_string()
        };

        div()
            .h(px(56.0))
            .w_full()
            .flex_none()
            .px_4()
            .bg(color(HEX_PANEL))
            .border_b_1()
            .border_color(color(HEX_BORDER))
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            // Brand
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(
                        div()
                            .font_family(FONT_HEADLINE)
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(HEX_PRIMARY_DEEP))
                            .child("WorldTree"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(HEX_TEXT_SECONDARY))
                            .child("· 概念依赖图谱工坊"),
                    ),
            )
            // Center view switcher + search box
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        SegmentedControl::new(
                            "top-view-mode",
                            view_mode_to_str(self.controller.config.graph_view_mode),
                        )
                        .size(ControlSize::Sm)
                        .segment("subtree", "局部子树", None)
                        .segment("global", "全局拓扑", None)
                        .segment("redlink", "红链任务池", None)
                        .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                            let mode = match val.as_ref() {
                                "global" => GraphViewMode::GlobalTopology,
                                "redlink" => GraphViewMode::RedLinkPool,
                                _ => GraphViewMode::Subtree,
                            };
                            this.controller.set_graph_view_mode(mode);
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .id("top-search-trigger")
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .px_2p5()
                            .py_1()
                            .w(px(210.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(color(HEX_BORDER))
                            .bg(color(0xf8fafc))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_search_dialog = true;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        Icon::new(IconName::Search)
                                            .size(IconSize::Xs)
                                            .color(color(0x74777f)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(color(0x74777f))
                                            .child("检索引理与公理..."),
                                    ),
                            )
                            .child(
                                div()
                                    .px_1()
                                    .rounded(px(3.0))
                                    .bg(color(0xe2e8f0))
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(color(HEX_TEXT_SECONDARY))
                                    .child("⌘K"),
                            ),
                    ),
            )
            // Right actions
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(if status_ok {
                                color(0x9ad1cb)
                            } else {
                                color(0xfca5a5)
                            })
                            .bg(if status_ok {
                                color(HEX_ANCHOR_TINT)
                            } else {
                                color(HEX_ERROR_TINT)
                            })
                            .child(
                                Icon::new(if status_ok {
                                    IconName::CircleCheck
                                } else {
                                    IconName::CircleAlert
                                })
                                .size(IconSize::Xs)
                                .color(if status_ok {
                                    color(HEX_ANCHOR)
                                } else {
                                    color(HEX_ERROR)
                                }),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if status_ok {
                                        color(HEX_ANCHOR)
                                    } else {
                                        color(HEX_ERROR)
                                    })
                                    .child(status_label),
                            ),
                    )
                    .child(
                        Button::new("btn-workspace-picker", ws_name)
                            .variant(ButtonVariant::Outline)
                            .size(ControlSize::Sm)
                            .icon(IconName::FolderOpen)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let current = this.controller.store.root_dir().display().to_string();
                                this.workspace_path_input
                                    .update(cx, |i, cx| i.set_text(current, cx));
                                this.show_workspace_dialog = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-export-jsonl", "导出")
                            .variant(ButtonVariant::Secondary)
                            .size(ControlSize::Sm)
                            .icon(IconName::Download)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_export_panel = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-auto-pr", pr_cta_label)
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .icon(IconName::GitPullRequest)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sync_pr_inputs_from_store(cx);
                                this.show_pr_modal = true;
                                cx.notify();
                            })),
                    ),
            )
    }
}
