use super::WorldTreeWorkbench;
use crate::theme::{
    FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_BORDER, HEX_PRIMARY, HEX_TEXT_PRIMARY,
    HEX_TEXT_SECONDARY, color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant};
use ely_gpui_component::feedback::Alert;
use ely_gpui_component::forms::PathInput;
use ely_gpui_component::overlays::Dialog;
use ely_gpui_component::primitives::{IconName, Severity};
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::path::PathBuf;

impl WorldTreeWorkbench {
    pub fn render_export_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bundle = self.controller.preview_export_bundle();
        let stats = &bundle.stats;
        let can_export = self.controller.store_dag.cycles.is_empty()
            && self.controller.store_validation.can_submit;

        let view_close = cx.entity().clone();
        Dialog::new(
            "jsonl-export-dialog",
            "导出标准 JSONL 训练语料",
            move |_, cx| {
                view_close.update(cx, |this, cx| {
                    this.show_export_panel = false;
                    cx.notify();
                });
            },
        )
        .detail("仅读取通过结构与无环校验的卡片，导出标准 OpenAI `messages` 格式 JSONL 及统计摘要。")
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .w(px(520.0))
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap_2()
                        .child(stat_card("有效概念", format!("{}/{}", stats.valid_concepts, stats.total_concepts)))
                        .child(stat_card("最大深度", format!("L{}", stats.max_depth)))
                        .child(stat_card("待定红链", stats.red_link_count.to_string()))
                        .child(stat_card("逻辑卡片", format!("{}/{}", stats.valid_logic_cards, stats.total_logic_cards)))
                        .child(stat_card("对话总轮次", stats.total_dialogue_turns.to_string()))
                        .child(stat_card("QA 样本", stats.qa_samples.to_string()))
                        .child(stat_card("推演对话", stats.dialogue_samples.to_string()))
                        .child(stat_card("估算 Tokens", stats.estimated_tokens.to_string())),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(HEX_TEXT_PRIMARY))
                                .child("导出目标文件夹"),
                        )
                        .child(
                            PathInput::new("export-out-dir", &self.export_dir_input)
                                .directories(),
                        ),
                )
                .child(
                    div()
                        .p_2p5()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(color(HEX_BORDER))
                        .bg(color(0xf8fafc))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .font_family(FONT_MONO)
                        .text_xs()
                        .text_color(color(HEX_TEXT_SECONDARY))
                        .child("将生成以下标准训练数据文件：")
                        .child(format!("• concepts_qa.jsonl ({} 条)", stats.qa_samples))
                        .child(format!("• recursive_dialogues.jsonl ({} 条)", stats.dialogue_samples))
                        .child(format!("• logic_reasoning.jsonl ({} 条)", stats.logic_samples))
                        .child(format!("• dataset_merged.jsonl ({} 条)", stats.merged_samples))
                        .child("• export_stats.json"),
                )
                .when(!can_export, |d| {
                    d.child(
                        Alert::new(
                            "export-blocked-alert",
                            Severity::Danger,
                            "导出受阻：存在循环闭环或阻断校验错误",
                        )
                        .body("请先修复所有循环依赖与必填字段错误后再导出标准训练语料。"),
                    )
                })
                .when_some(self.export_result_msg.clone(), |d, msg| {
                    d.child(
                        div()
                            .p_2()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(color(0x9ad1cb))
                            .bg(color(HEX_ANCHOR_TINT))
                            .text_xs()
                            .text_color(color(HEX_ANCHOR))
                            .child(msg),
                    )
                }),
        )
        .action({
            let view = cx.entity().clone();
            move |close| {
                Button::new("export-cancel", "关闭")
                    .variant(ButtonVariant::Outline)
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.show_export_panel = false;
                            cx.notify();
                        });
                        close(window, cx);
                    })
            }
        })
        .action({
            let view = cx.entity().clone();
            move |_,| {
                Button::new("export-run", "导出 JSONL 语料包")
                    .variant(ButtonVariant::Primary)
                    .icon(IconName::Download)
                    .disabled(!can_export)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            let raw = this.export_dir_input.read(cx).text().trim().to_string();
                            let out_dir = if raw.is_empty() {
                                this.controller.store.root_dir().join("exports")
                            } else {
                                PathBuf::from(raw)
                            };
                            match this.controller.export_jsonl_to_dir(&out_dir) {
                                Ok(stats) => {
                                    let msg = format!(
                                        "导出完成：{} 条合并样本（约 {} tokens）已写入 {}",
                                        stats.merged_samples,
                                        stats.estimated_tokens,
                                        out_dir.display()
                                    );
                                    this.export_result_msg = Some(msg.clone());
                                    this.toast(msg, Severity::Success, cx);
                                }
                                Err(e) => {
                                    this.toast(e.to_string(), Severity::Danger, cx);
                                }
                            }
                            cx.notify();
                        });
                    })
            }
        })
    }
}

fn stat_card(label: &'static str, value: String) -> impl IntoElement {
    div()
        .p_2()
        .rounded(px(4.0))
        .border_1()
        .border_color(color(HEX_BORDER))
        .bg(color(0xffffff))
        .flex()
        .flex_col()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .text_color(color(HEX_TEXT_SECONDARY))
                .child(label),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(color(HEX_PRIMARY))
                .child(value),
        )
}
