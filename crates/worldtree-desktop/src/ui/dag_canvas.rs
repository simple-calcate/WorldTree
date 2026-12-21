use super::WorldTreeWorkbench;
use crate::config::GraphViewMode;
use crate::graph_layout::{MAX_ZOOM, MIN_ZOOM, PositionedEdge};
use crate::theme::{
    CANVAS_DOT_SPACING, FONT_HEADLINE, FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_MID, HEX_ANCHOR_TINT,
    HEX_BORDER, HEX_BORDER_STRONG, HEX_CANVAS_BG, HEX_CANVAS_DOT, HEX_ERROR, HEX_ERROR_DEEP,
    HEX_ERROR_TINT, HEX_PANEL, HEX_PRIMARY, HEX_PRIMARY_TINT, HEX_TEXT_PRIMARY,
    HEX_TEXT_SECONDARY, color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant, IconButton};
use ely_gpui_component::forms::Slider;
use ely_gpui_component::primitives::{Icon, IconName, Severity};
use ely_gpui_component::theme::{ControlSize, IconSize};
use gpui::{
    Bounds, Context, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, Pixels, Point, Styled, Window, canvas, div, fill, point, prelude::*, px, size,
};
use worldtree_core::DagNodeStatus;

impl WorldTreeWorkbench {
    pub fn render_dag_canvas(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view_mode = self.controller.config.graph_view_mode;
        let layout_dir = self.controller.config.layout_direction;
        let hops = self.controller.config.subtree_hops;
        let viewport = self.controller.viewport;
        let dag = &self.controller.preview_dag;
        let cycle_ok = dag.cycles.is_empty();

        let focused_title = self
            .controller
            .focus_id
            .as_deref()
            .and_then(|id| dag.nodes.get(id))
            .map(|n| (n.title.clone(), n.depth))
            .unwrap_or_else(|| ("未聚焦".to_string(), 0));

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(color(HEX_CANVAS_BG))
            // Single-line HUD bar
            .child(
                div()
                    .h(px(44.0))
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
                    // Breadcrumb
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .flex_none()
                            .text_xs()
                            .child(div().text_color(color(0x64748b)).child("图谱"))
                            .child(div().text_color(color(0x94a3b8)).child("/"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(color(HEX_PRIMARY))
                                    .text_color(color(0xffffff))
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .child(focused_title.0),
                                    )
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_xs()
                                            .child(format!("L{}", focused_title.1)),
                                    ),
                            ),
                    )
                    // Inline 4-item legend
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .overflow_hidden()
                            .font_family(FONT_MONO)
                            .text_xs()
                            .text_color(color(HEX_TEXT_SECONDARY))
                            .child(legend_dot(color(HEX_ANCHOR_MID), "L0 观测锚点"))
                            .child(legend_dot(color(HEX_PRIMARY), "L1/L2 定义概念"))
                            .child(legend_dot(color(HEX_ERROR_DEEP), "待定红链 / 闭环"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if cycle_ok {
                                        color(HEX_ANCHOR)
                                    } else {
                                        color(HEX_ERROR)
                                    })
                                    .child(if cycle_ok {
                                        "DAG: 无环校验正常"
                                    } else {
                                        "DAG: 检测到循环闭环"
                                    }),
                            ),
                    )
                    // Right HUD pills
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .flex_none()
                            .child(
                                Button::new("btn-layout-dir", layout_dir.label())
                                    .variant(ButtonVariant::Ghost)
                                    .size(ControlSize::Sm)
                                    .icon(IconName::GitBranch)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = this.controller.config.layout_direction.next();
                                        this.controller.set_layout_direction(next);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(color(0xf1f5f9))
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(color(HEX_TEXT_SECONDARY))
                                    .child(format!("{}%", (viewport.zoom * 100.0).round() as i32)),
                            ),
                    ),
            )
            // Body: RedLinkPool table view OR interactive DAG canvas
            .child(match view_mode {
                GraphViewMode::RedLinkPool => self.render_redlink_pool_view(cx).into_any_element(),
                GraphViewMode::Subtree | GraphViewMode::GlobalTopology => {
                    self.render_interactive_graph_viewport(hops, cx).into_any_element()
                }
            })
    }

    fn render_interactive_graph_viewport(
        &self,
        hops: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let viewport = self.controller.viewport;
        let layout = self.controller.graph_layout.clone();
        let dag = &self.controller.preview_dag;
        let concepts = self.controller.store.concepts();
        let view_entity = cx.entity().clone();

        let zoom = viewport.zoom;
        let pan_x = viewport.pan_x;
        let pan_y = viewport.pan_y;

        let edges_for_paint = layout.edges.clone();
        let nodes_for_cards = layout.nodes.clone();

        let card_elements: Vec<gpui::AnyElement> = nodes_for_cards
            .into_iter()
            .map(|node| {
                let (sx, sy) = viewport.to_screen(node.x, node.y);
                let w = (node.width * zoom).max(110.0);
                let h = (node.height * zoom).max(62.0);
                let node_id = node.id.clone();
                let node_title = node.title.clone();

                let snippet = concepts
                    .iter()
                    .find(|c| c.id == node.id)
                    .map(|c| {
                        if c.definition.trim().is_empty() {
                            "暂无定义描述".to_string()
                        } else {
                            c.definition.clone()
                        }
                    })
                    .unwrap_or_else(|| format!("未闭合引用词条（被引用 {} 次）", node.citation_count));

                let (card_bg, border_color, badge_bg, badge_fg, badge_text) = if node.is_cyclic {
                    (
                        color(HEX_ERROR_TINT),
                        color(HEX_ERROR),
                        color(HEX_ERROR),
                        color(0xffffff),
                        "闭环告警".to_string(),
                    )
                } else if node.is_red_link {
                    (
                        color(HEX_ERROR_TINT),
                        color(HEX_ERROR_DEEP),
                        color(HEX_ERROR_DEEP),
                        color(0xffffff),
                        "待定红链".to_string(),
                    )
                } else if node.status == DagNodeStatus::Anchor {
                    (
                        color(HEX_ANCHOR_TINT),
                        color(HEX_ANCHOR_MID),
                        color(0xb5ede7),
                        color(HEX_ANCHOR),
                        "L0 观测锚点".to_string(),
                    )
                } else if node.is_focused {
                    (
                        color(HEX_PANEL),
                        color(HEX_PRIMARY),
                        color(HEX_PRIMARY),
                        color(0xffffff),
                        format!("L{} 当前聚焦", node.depth),
                    )
                } else {
                    (
                        color(HEX_PANEL),
                        color(HEX_BORDER_STRONG),
                        color(HEX_PRIMARY_TINT),
                        color(HEX_PRIMARY),
                        format!("L{} 概念", node.depth),
                    )
                };

                let mut card_div = div()
                    .id(gpui::SharedString::from(format!("dag-node-{}", node.id)))
                    .absolute()
                    .left(px(sx))
                    .top(px(sy))
                    .w(px(w))
                    .h(px(h))
                    .p_2p5()
                    .rounded(px(4.0))
                    .bg(card_bg)
                    .border_color(border_color)
                    .cursor_pointer()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if node.is_red_link {
                                match this.controller.claim_redlink_and_focus(&node_title) {
                                    Ok(claimed) => {
                                        this.sync_all_editor_inputs(cx);
                                        this.rebuild_dynamic_inputs(window, cx);
                                        this.toast(
                                            format!("已快速创建概念草稿「{}」", claimed.title),
                                            Severity::Info,
                                            cx,
                                        );
                                    }
                                    Err(err) => this.toast(err.to_string(), Severity::Danger, cx),
                                }
                            } else {
                                this.controller.select_concept(&node_id);
                                this.sync_all_editor_inputs(cx);
                                this.rebuild_dynamic_inputs(window, cx);
                            }
                            cx.notify();
                        }),
                    );

                if node.is_red_link {
                    card_div = card_div.border(px(1.5)).border_dashed();
                } else if node.is_focused || node.is_cyclic || node.status == DagNodeStatus::Anchor {
                    card_div = card_div.border_2();
                } else {
                    card_div = card_div.border_1();
                }

                card_div
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_1()
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(3.0))
                                    .bg(badge_bg)
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(badge_fg)
                                    .child(badge_text),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(color(0x64748b))
                                    .child(if node.is_red_link {
                                        format!("{}引用", node.citation_count)
                                    } else {
                                        format!("{}入·{}出", node.in_degree, node.out_degree)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .font_family(FONT_HEADLINE)
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(if node.is_red_link || node.is_cyclic {
                                color(HEX_ERROR)
                            } else if node.status == DagNodeStatus::Anchor {
                                color(HEX_ANCHOR)
                            } else {
                                color(HEX_PRIMARY)
                            })
                            .truncate()
                            .child(node.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if node.is_red_link {
                                color(HEX_ERROR_DEEP)
                            } else {
                                color(HEX_TEXT_SECONDARY)
                            })
                            .truncate()
                            .child(if node.is_red_link {
                                "点击快速新建".to_string()
                            } else {
                                snippet
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        let is_subtree = self.controller.config.graph_view_mode == GraphViewMode::Subtree;
        let cycle_banner = if !dag.cycles.is_empty() {
            let paths = dag
                .cycles
                .iter()
                .map(|c| c.path_display.as_str())
                .collect::<Vec<_>>()
                .join("  |  ");
            Some(paths)
        } else {
            None
        };

        div()
            .id("dag-canvas-viewport")
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .bg(color(HEX_CANVAS_BG))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.canvas_dragging = true;
                    this.last_drag_pos = Some(ev.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                if this.canvas_dragging {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.canvas_dragging = false;
                        this.last_drag_pos = None;
                        cx.notify();
                        return;
                    }
                    if let Some(prev) = this.last_drag_pos {
                        let dx: f32 = (ev.position.x - prev.x).into();
                        let dy: f32 = (ev.position.y - prev.y).into();
                        this.controller.viewport.pan_by(dx, dy);
                        this.last_drag_pos = Some(ev.position);
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.canvas_dragging = false;
                    this.last_drag_pos = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.canvas_dragging {
                        this.canvas_dragging = false;
                        this.last_drag_pos = None;
                        cx.notify();
                    }
                }),
            )
            .on_scroll(cx.listener(|this, ev: &gpui::ScrollEvent, _, cx| {
                let delta = ev.delta.pixel_delta(px(20.0));
                let dx: f32 = delta.x.into();
                let dy: f32 = delta.y.into();
                if ev.modifiers.control || ev.modifiers.platform {
                    let factor = if dy < 0.0 { 1.12 } else { 0.89 };
                    let ax: f32 = ev.position.x.into();
                    let ay: f32 = ev.position.y.into();
                    this.controller.viewport.zoom_by(factor, ax, ay);
                } else {
                    this.controller.viewport.pan_by(dx, dy);
                }
                cx.notify();
            }))
            // Dot grid + Bezier edges canvas
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let w: f32 = bounds.size.width.into();
                        let h: f32 = bounds.size.height.into();
                        view_entity.update(cx, |this, _| {
                            this.canvas_viewport_size = (w, h);
                        });
                        bounds
                    },
                    move |bounds, _, window, _cx| {
                        paint_dot_grid(bounds, pan_x, pan_y, zoom, window);
                        for edge in &edges_for_paint {
                            paint_dag_edge(bounds.origin, edge, pan_x, pan_y, zoom, window);
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            // Positioned node cards
            .children(card_elements)
            // Cycle warning overlay banner
            .when_some(cycle_banner, |d, paths| {
                d.child(
                    div()
                        .absolute()
                        .top_3()
                        .left_4()
                        .right_4()
                        .px_3()
                        .py_2()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(color(HEX_ERROR))
                        .bg(color(HEX_ERROR_TINT))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::TriangleAlert)
                                .size(IconSize::Sm)
                                .color(color(HEX_ERROR)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(color(HEX_ERROR))
                                .child(format!("检测到循环定义闭环（已阻止提交）：{paths}")),
                        ),
                )
            })
            // Floating bottom-left zoom + depth controls
            .child(
                div()
                    .absolute()
                    .bottom_3()
                    .left_4()
                    .px_2()
                    .py_1()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(color(HEX_BORDER))
                    .bg(color(HEX_PANEL))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        IconButton::new("zoom-in", IconName::Plus)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("放大")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let (vw, vh) = this.canvas_viewport_size;
                                this.controller
                                    .viewport
                                    .zoom_by(1.2, vw * 0.5, vh * 0.5);
                                cx.notify();
                            })),
                    )
                    .child(
                        IconButton::new("zoom-out", IconName::Minus)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("缩小")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let (vw, vh) = this.canvas_viewport_size;
                                this.controller
                                    .viewport
                                    .zoom_by(1.0 / 1.2, vw * 0.5, vh * 0.5);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("zoom-reset", "1:1")
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.controller.viewport.reset();
                                cx.notify();
                            })),
                    )
                    .child(
                        IconButton::new("zoom-fit", IconName::Maximize2)
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .tooltip("适配窗口")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let (vw, vh) = this.canvas_viewport_size;
                                this.controller.fit_viewport(vw, vh);
                                cx.notify();
                            })),
                    )
                    .when(is_subtree, |bar| {
                        bar.child(div().w(px(1.0)).h(px(16.0)).bg(color(HEX_BORDER)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_1()
                                    .child(
                                        div()
                                            .font_family(FONT_MONO)
                                            .text_xs()
                                            .text_color(color(HEX_TEXT_SECONDARY))
                                            .child(format!("深度: {hops}")),
                                    )
                                    .child(
                                        div().w(px(88.0)).child({
                                            let view_slider = cx.entity().clone();
                                            Slider::new("subtree-depth-slider", hops as f64)
                                                .range(1.0, 4.0)
                                                .step(1.0)
                                                .label("子树展开深度")
                                                .on_change(move |val: f64, _, cx| {
                                                    let next = val.round().clamp(1.0, 4.0) as usize;
                                                    view_slider.update(cx, |this, cx| {
                                                        this.controller.set_subtree_hops(next);
                                                        cx.notify();
                                                    });
                                                })
                                        }),
                                    ),
                            )
                    }),
            )
    }

    fn render_redlink_pool_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let red_links = &self.controller.preview_dag.red_links;
        div()
            .id("redlink-pool-scroll")
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .font_family(FONT_HEADLINE)
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(HEX_TEXT_PRIMARY))
                                    .child("待认领红链任务池（按被引用次数降序）"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(HEX_TEXT_SECONDARY))
                                    .child("点击「认领并新建」即可将未闭合 [[词条]] 转化为标准概念草稿卡片。"),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded(px(4.0))
                            .bg(color(HEX_ERROR_TINT))
                            .border_1()
                            .border_color(color(0xfda4af))
                            .font_family(FONT_MONO)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(HEX_ERROR))
                            .child(format!("共 {} 个待定义词条", red_links.len())),
                    ),
            )
            .when(red_links.is_empty(), |d| {
                d.child(
                    div()
                        .p_6()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(color(0x9ad1cb))
                        .bg(color(HEX_ANCHOR_TINT))
                        .text_sm()
                        .text_color(color(HEX_ANCHOR))
                        .child("所有 [[概念]] 引用均已闭合，当前无待认领红链！"),
                )
            })
            .children(red_links.iter().map(|entry| {
                let term = entry.term.clone();
                let cited_by = entry
                    .cited_by_concepts
                    .iter()
                    .map(|c| c.title.clone())
                    .chain(entry.cited_by_logic.iter().map(|l| format!("逻辑: {}", l.title)))
                    .collect::<Vec<_>>()
                    .join("、");

                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .p_3()
                    .rounded(px(4.0))
                    .border(px(1.5))
                    .border_dashed()
                    .border_color(color(HEX_ERROR_DEEP))
                    .bg(color(HEX_PANEL))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(FONT_HEADLINE)
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color(HEX_ERROR))
                                            .child(format!("[[{}]]", entry.term)),
                                    )
                                    .child(
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded(px(3.0))
                                            .bg(color(HEX_ERROR_TINT))
                                            .font_family(FONT_MONO)
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(color(HEX_ERROR))
                                            .child(format!("被引用 {} 次", entry.citation_count)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(color(HEX_TEXT_SECONDARY))
                                    .child(format!("引用来源：{cited_by}")),
                            ),
                    )
                    .child(
                        Button::new(gpui::SharedString::from(format!("claim-pool-{}", entry.node_id)), "认领并新建")
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .icon(IconName::Plus)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                match this.controller.claim_redlink_and_focus(&term) {
                                    Ok(card) => {
                                        this.sync_all_editor_inputs(cx);
                                        this.rebuild_dynamic_inputs(window, cx);
                                        this.toast(
                                            format!("已认领红链「{}」", card.title),
                                            Severity::Success,
                                            cx,
                                        );
                                    }
                                    Err(e) => this.toast(e.to_string(), Severity::Danger, cx),
                                }
                                cx.notify();
                            })),
                    )
            }))
    }
}

fn legend_dot(dot_color: Hsla, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(dot_color))
        .child(label)
}

fn paint_dot_grid(bounds: Bounds<Pixels>, pan_x: f32, pan_y: f32, zoom: f32, window: &mut Window) {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let mut step = CANVAS_DOT_SPACING * zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    while step < 12.0 {
        step *= 2.0;
    }
    let ox: f32 = bounds.origin.x.into();
    let oy: f32 = bounds.origin.y.into();
    let start_x = pan_x.rem_euclid(step);
    let start_y = pan_y.rem_euclid(step);
    let dot_color = color(HEX_CANVAS_DOT);
    let dot_size = px(2.0);

    let mut y = start_y;
    while y < h {
        let mut x = start_x;
        while x < w {
            window.paint_quad(fill(
                Bounds::new(point(px(ox + x), px(oy + y)), size(dot_size, dot_size)),
                dot_color,
            ));
            x += step;
        }
        y += step;
    }
}

fn paint_dag_edge(
    origin: Point<Pixels>,
    edge: &PositionedEdge,
    pan_x: f32,
    pan_y: f32,
    zoom: f32,
    window: &mut Window,
) {
    let to_screen = |wx: f32, wy: f32| -> Point<Pixels> {
        origin + point(px(wx * zoom + pan_x), px(wy * zoom + pan_y))
    };

    let from = to_screen(edge.from_x, edge.from_y);
    let to = to_screen(edge.to_x, edge.to_y);
    let ctrl_a = to_screen(edge.ctrl_a_x, edge.ctrl_a_y);
    let ctrl_b = to_screen(edge.ctrl_b_x, edge.ctrl_b_y);

    let stroke_color = if edge.is_cyclic {
        color(HEX_ERROR)
    } else if edge.is_red_link {
        color(HEX_ERROR_DEEP)
    } else {
        color(HEX_PRIMARY)
    };

    let stroke_w = px((2.0 * zoom).clamp(1.2, 3.5));
    let mut path = PathBuilder::stroke(stroke_w);
    if edge.is_red_link || edge.is_cyclic {
        path = path.dash_array(&[px((5.0 * zoom).max(3.0)), px((4.0 * zoom).max(2.0))]);
    }
    path.move_to(from);
    path.cubic_bezier_to(to, ctrl_a, ctrl_b);
    if let Ok(built) = path.build() {
        window.paint_path(built, stroke_color);
    }

    // Arrowhead aligned with final tangent (ctrl_b -> to)
    let tx: f32 = to.x.into();
    let ty: f32 = to.y.into();
    let cx: f32 = ctrl_b.x.into();
    let cy: f32 = ctrl_b.y.into();
    let dx = tx - cx;
    let dy = ty - cy;
    let len = (dx * dx + dy * dy).sqrt();
    if len > 0.5 {
        let ux = dx / len;
        let uy = dy / len;
        let head_len = (9.0 * zoom).clamp(6.0, 12.0);
        let head_half = (4.5 * zoom).clamp(3.0, 6.0);
        let bx = tx - ux * head_len;
        let by = ty - uy * head_len;
        let px_perp = -uy * head_half;
        let py_perp = ux * head_half;

        let mut arrow = PathBuilder::fill();
        arrow.move_to(point(px(tx), px(ty)));
        arrow.line_to(point(px(bx + px_perp), px(by + py_perp)));
        arrow.line_to(point(px(bx - px_perp), px(by - py_perp)));
        arrow.close();
        if let Ok(built_arrow) = arrow.build() {
            window.paint_path(built_arrow, stroke_color);
        }
    }
}
