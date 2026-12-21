use super::{WorldTreeWorkbench, platform_to_str, spawn_tokio_task};
use crate::theme::{
    FONT_MONO, HEX_ANCHOR, HEX_ANCHOR_TINT, HEX_BORDER, HEX_ERROR, HEX_ERROR_TINT, HEX_PRIMARY,
    HEX_PRIMARY_TINT, HEX_TEXT_PRIMARY, HEX_TEXT_SECONDARY, color,
};
use ely_gpui_component::buttons::{Button, ButtonVariant, SegmentedControl};
use ely_gpui_component::feedback::Alert;
use ely_gpui_component::forms::Input;
use ely_gpui_component::overlays::Dialog;
use ely_gpui_component::primitives::{Icon, IconName, Severity};
use ely_gpui_component::theme::{ControlSize, IconSize};
use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::time::Duration;
use worldtree_core::{
    ContributionStatus, DeviceTokenPoll, GITEE_NO_DEVICE_FLOW_NOTICE, GitHostClient, GitPlatform,
    StepStatus,
};

impl WorldTreeWorkbench {
    pub fn render_pr_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.controller.store.repo_config().clone();
        let changes = self.controller.draft_changes();
        let cycle_ok = self.controller.store_dag.cycles.is_empty();
        let can_submit = cycle_ok && self.controller.store_validation.can_submit && !changes.is_empty();
        let contributions = self.controller.store.contributions().to_vec();
        let device_code = self.controller.github_device_code.clone();
        let steps = if !self.pr_progress_steps.is_empty() {
            self.pr_progress_steps.clone()
        } else {
            self.controller.submit_steps.clone()
        };
        let last_synced = self
            .controller
            .store
            .last_synced_at()
            .unwrap_or("尚未同步上游")
            .to_string();

        let view_close = cx.entity().clone();
        Dialog::new(
            "auto-pr-modal",
            "GitHub / Gitee 一键自动提交贡献 PR",
            move |_, cx| {
                view_close.update(cx, |this, cx| {
                    this.show_pr_modal = false;
                    cx.notify();
                });
            },
        )
        .detail("纯 HTTP REST API 引擎（零 libgit2）：自动 Fork、同步上游 SHA、建分支、写入变更并附带无环校验报告发起 PR。")
        .child(
            div()
                .id("auto-pr-modal-scroll")
                .flex()
                .flex_col()
                .gap_3()
                .w(px(620.0))
                .max_h(px(560.0))
                .overflow_y_scroll()
                // Platform & Repo Config
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            SegmentedControl::new("pr-platform-switch", platform_to_str(cfg.platform))
                                .size(ControlSize::Sm)
                                .segment("github", "GitHub (支持 Device Flow)", None)
                                .segment("gitee", "Gitee (OAuth 回环 / PAT)", None)
                                .on_change(cx.listener(|this, val: &gpui::SharedString, _, cx| {
                                    let mut next_cfg = this.apply_pr_inputs_to_store(cx);
                                    next_cfg.platform = if val.as_ref() == "gitee" {
                                        GitPlatform::Gitee
                                    } else {
                                        GitPlatform::GitHub
                                    };
                                    let _ = this.controller.update_repo_config(next_cfg);
                                    this.controller.github_device_code = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("btn-sync-upstream", "同步上游快照")
                                .variant(ButtonVariant::Outline)
                                .size(ControlSize::Sm)
                                .icon(IconName::RefreshCw)
                                .loading(self.pr_sync_busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let sync_cfg = this.apply_pr_inputs_to_store(cx);
                                    let start_root = this.controller.store.root_dir().to_path_buf();
                                    this.pr_sync_busy = true;
                                    let client = this.controller.git_client.clone();
                                    spawn_tokio_task(
                                        cx,
                                        async move { client.sync_upstream_corpus(&sync_cfg).await },
                                        move |this, res, cx| {
                                            this.pr_sync_busy = false;
                                            if this.controller.store.root_dir() != start_root.as_path() {
                                                this.toast(
                                                    "工作区已切换，已忽略旧工作区的上游同步结果。",
                                                    Severity::Info,
                                                    cx,
                                                );
                                                return;
                                            }
                                            match res {
                                                Ok(snapshot) => {
                                                    match this
                                                        .controller
                                                        .store
                                                        .apply_synced_snapshot(snapshot, false)
                                                    {
                                                        Ok(outcome) => {
                                                            this.controller.recompute();
                                                            this.sync_all_editor_inputs(cx);
                                                            this.toast(
                                                                format!(
                                                                    "上游同步成功：更新 {} 概念 / {} 逻辑（保留 {} 项本地草稿）",
                                                                    outcome.updated_concepts,
                                                                    outcome.updated_logic,
                                                                    outcome.preserved_dirty_ids.len()
                                                                ),
                                                                Severity::Success,
                                                                cx,
                                                            );
                                                        }
                                                        Err(e) => this.toast(
                                                            e.to_string(),
                                                            Severity::Danger,
                                                            cx,
                                                        ),
                                                    }
                                                }
                                                Err(e) => {
                                                    this.toast(e.to_string(), Severity::Danger, cx);
                                                }
                                            }
                                        },
                                    );
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(color(HEX_TEXT_SECONDARY))
                        .child(format!(
                            "待提交草稿：{} 个文件 · 上次上游同步：{last_synced}",
                            changes.len()
                        )),
                )
                .child(
                    div()
                        .grid()
                        .grid_cols(3)
                        .gap_2()
                        .child(labeled_input("仓库 Owner", &self.pr_owner_input))
                        .child(labeled_input("仓库 Repo", &self.pr_repo_input))
                        .child(labeled_input("目标分支", &self.pr_branch_input)),
                )
                // Auth Section
                .child(
                    div()
                        .p_3()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(color(HEX_BORDER))
                        .bg(color(0xf8fafc))
                        .flex()
                        .flex_col()
                        .gap_2()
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
                                        .child("账号授权与访问令牌"),
                                )
                                .when(!cfg.username.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded(px(4.0))
                                            .bg(color(HEX_ANCHOR_TINT))
                                            .font_family(FONT_MONO)
                                            .text_xs()
                                            .text_color(color(HEX_ANCHOR))
                                            .child(format!("已登录：@{}", cfg.username)),
                                    )
                                }),
                        )
                        .when(cfg.platform == GitPlatform::Gitee, |d| {
                            d.child(
                                Alert::new("gitee-notice", Severity::Info, "Gitee 授权说明")
                                    .body(GITEE_NO_DEVICE_FLOW_NOTICE),
                            )
                        })
                        .child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap_2()
                                .child(labeled_input("OAuth Client ID", &self.pr_client_id_input))
                                .child(labeled_input(
                                    if cfg.platform == GitPlatform::Gitee {
                                        "OAuth Client Secret"
                                    } else {
                                        "Private Token (可选直填)"
                                    },
                                    if cfg.platform == GitPlatform::Gitee {
                                        &self.pr_client_secret_input
                                    } else {
                                        &self.pr_token_input
                                    },
                                )),
                        )
                        .when(cfg.platform == GitPlatform::Gitee, |d| {
                            d.child(labeled_input("Gitee 私人令牌 (Private Token)", &self.pr_token_input))
                        })
                        .child(match cfg.platform {
                            GitPlatform::GitHub => div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Button::new("btn-gh-device-start", "获取 GitHub 8位配对码")
                                                .variant(ButtonVariant::Secondary)
                                                .size(ControlSize::Sm)
                                                .icon(IconName::Key)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let auth_cfg = this.apply_pr_inputs_to_store(cx);
                                                    let client = this.controller.git_client.clone();
                                                    spawn_tokio_task(
                                                        cx,
                                                        async move {
                                                            client
                                                                .request_github_device_code(&auth_cfg)
                                                                .await
                                                        },
                                                        |this, res, cx| match res {
                                                            Ok(info) => {
                                                                let _ = open_browser_url(&info.verification_uri);
                                                                this.controller.github_device_code =
                                                                    Some(info);
                                                                this.toast(
                                                                    "已获取 GitHub 8位配对码，请在浏览器输入完成授权。",
                                                                    Severity::Info,
                                                                    cx,
                                                                );
                                                            }
                                                            Err(e) => this.toast(
                                                                e.to_string(),
                                                                Severity::Danger,
                                                                cx,
                                                            ),
                                                        },
                                                    );
                                                })),
                                        )
                                        .when(device_code.is_some(), |d| {
                                            d.child(
                                                Button::new("btn-gh-device-poll", "完成授权检查")
                                                    .variant(ButtonVariant::Primary)
                                                    .size(ControlSize::Sm)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let auth_cfg = this.apply_pr_inputs_to_store(cx);
                                                        let Some(info) =
                                                            this.controller.github_device_code.clone()
                                                        else {
                                                            return;
                                                        };
                                                        let client =
                                                            this.controller.git_client.clone();
                                                        spawn_tokio_task(
                                                            cx,
                                                            async move {
                                                                client
                                                                    .poll_github_device_token(
                                                                        &auth_cfg,
                                                                        &info.device_code,
                                                                    )
                                                                    .await
                                                            },
                                                            |this, res, cx| match res {
                                                                Ok(DeviceTokenPoll::Pending {
                                                                    suggested_interval_secs,
                                                                    ..
                                                                }) => {
                                                                    if let Some(d) = &mut this
                                                                        .controller
                                                                        .github_device_code
                                                                    {
                                                                        d.interval =
                                                                            suggested_interval_secs;
                                                                    }
                                                                    this.toast(
                                                                        "尚未完成浏览器授权，请确认后再次检查。",
                                                                        Severity::Warning,
                                                                        cx,
                                                                    );
                                                                }
                                                                Ok(DeviceTokenPoll::Authorized {
                                                                    access_token,
                                                                    username,
                                                                }) => {
                                                                    let mut c = this
                                                                        .controller
                                                                        .store
                                                                        .repo_config()
                                                                        .clone();
                                                                    c.token = access_token.clone();
                                                                    c.username = username.clone();
                                                                    let _ = this
                                                                        .controller
                                                                        .update_repo_config(c);
                                                                    this.pr_token_input.update(
                                                                        cx,
                                                                        |i, cx| {
                                                                            i.set_text(
                                                                                access_token,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    );
                                                                    this.controller
                                                                        .github_device_code = None;
                                                                    this.toast(
                                                                        format!(
                                                                            "GitHub 授权成功：@{username}"
                                                                        ),
                                                                        Severity::Success,
                                                                        cx,
                                                                    );
                                                                }
                                                                Err(e) => this.toast(
                                                                    e.to_string(),
                                                                    Severity::Danger,
                                                                    cx,
                                                                ),
                                                            },
                                                        );
                                                    })),
                                            )
                                        }),
                                )
                                .when_some(device_code, |box_div, info| {
                                    box_div.child(
                                        div()
                                            .p_2p5()
                                            .rounded(px(4.0))
                                            .border_1()
                                            .border_color(color(HEX_PRIMARY))
                                            .bg(color(HEX_PRIMARY_TINT))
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
                                                            .text_xs()
                                                            .text_color(color(HEX_TEXT_SECONDARY))
                                                            .child(format!(
                                                                "请访问 {} 并输入配对码：",
                                                                info.verification_uri
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(FONT_MONO)
                                                            .text_lg()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(color(HEX_PRIMARY))
                                                            .child(info.user_code.clone()),
                                                    ),
                                            )
                                            .child(
                                                Button::new("open-gh-device-url", "打开授权页")
                                                    .variant(ButtonVariant::Outline)
                                                    .size(ControlSize::Sm)
                                                    .on_click(move |_, _, _| {
                                                        let _ = open_browser_url(
                                                            &info.verification_uri,
                                                        );
                                                    }),
                                            ),
                                    )
                                })
                                .into_any_element(),
                            GitPlatform::Gitee => div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Button::new("btn-gitee-oauth", "浏览器 OAuth 授权码登录")
                                        .variant(ButtonVariant::Secondary)
                                        .size(ControlSize::Sm)
                                        .icon(IconName::ExternalLink)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let auth_cfg = this.apply_pr_inputs_to_store(cx);
                                            let client = this.controller.git_client.clone();
                                            spawn_tokio_task(
                                                cx,
                                                async move {
                                                    let (listener, redirect_uri) =
                                                        GitHostClient::bind_oauth_loopback_listener()
                                                            .await?;
                                                    let state = format!(
                                                        "wt_{}",
                                                        chrono::Utc::now().timestamp_millis()
                                                    );
                                                    let auth_url =
                                                        GitHostClient::gitee_oauth_authorize_url(
                                                            &auth_cfg,
                                                            &redirect_uri,
                                                            &state,
                                                        )?;
                                                    let _ = open_browser_url(&auth_url);
                                                    let code =
                                                        GitHostClient::await_oauth_loopback_code(
                                                            listener,
                                                            &state,
                                                            Duration::from_secs(180),
                                                        )
                                                        .await?;
                                                    client
                                                        .exchange_gitee_oauth_code(
                                                            &auth_cfg,
                                                            &code,
                                                            &redirect_uri,
                                                        )
                                                        .await
                                                },
                                                |this, res, cx| match res {
                                                    Ok(identity) => {
                                                        let mut c = this
                                                            .controller
                                                            .store
                                                            .repo_config()
                                                            .clone();
                                                        c.token = identity.access_token.clone();
                                                        c.username = identity.username.clone();
                                                        let _ =
                                                            this.controller.update_repo_config(c);
                                                        this.pr_token_input.update(cx, |i, cx| {
                                                            i.set_text(identity.access_token, cx)
                                                        });
                                                        this.toast(
                                                            format!(
                                                                "Gitee 授权成功：@{}",
                                                                identity.username
                                                            ),
                                                            Severity::Success,
                                                            cx,
                                                        );
                                                    }
                                                    Err(e) => this.toast(
                                                        e.to_string(),
                                                        Severity::Danger,
                                                        cx,
                                                    ),
                                                },
                                            );
                                        })),
                                )
                                .into_any_element(),
                        }),
                )
                // Validation Blocker Warning if invalid
                .when(!cycle_ok || !self.controller.store_validation.can_submit, |d| {
                    d.child(
                        Alert::new(
                            "pr-blocked-alert",
                            Severity::Danger,
                            "当前存在闭环或阻断错误，无法发起 PR",
                        )
                        .body("请先在右侧编辑器的质检面板修复循环依赖与缺失必填项。"),
                    )
                })
                // Progress Steps
                .when(!steps.is_empty(), |d| {
                    d.child(
                        div()
                            .p_2p5()
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(color(HEX_BORDER))
                            .bg(color(0xffffff))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(color(HEX_TEXT_PRIMARY))
                                    .child("PR 提交流水线进度"),
                            )
                            .children(steps.into_iter().map(|step| {
                                let (ic, col) = match step.status {
                                    StepStatus::Done => (IconName::CircleCheck, color(HEX_ANCHOR)),
                                    StepStatus::Running => (IconName::LoaderCircle, color(HEX_PRIMARY)),
                                    StepStatus::Error => (IconName::CircleX, color(HEX_ERROR)),
                                    StepStatus::Pending => (IconName::Circle, color(0x94a3b8)),
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(Icon::new(ic).size(IconSize::Xs).color(col))
                                            .child(step.label),
                                    )
                                    .when_some(step.detail, |r, det| {
                                        r.child(
                                            div()
                                                .font_family(FONT_MONO)
                                                .text_xs()
                                                .text_color(color(HEX_TEXT_SECONDARY))
                                                .truncate()
                                                .child(det),
                                        )
                                    })
                            })),
                    )
                })
                // Contribution History
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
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
                                        .child(format!("我的贡献记录 ({})", contributions.len())),
                                )
                                .child(
                                    Button::new("btn-refresh-pr-status", "刷新审核状态")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ControlSize::Sm)
                                        .icon(IconName::RefreshCw)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let cfg_now = this.apply_pr_inputs_to_store(cx);
                                            let token = cfg_now.token.trim().to_string();
                                            let records: Vec<_> = this
                                                .controller
                                                .store
                                                .contributions()
                                                .iter()
                                                .filter(|r| r.pr_number.is_some())
                                                .cloned()
                                                .collect();
                                            if token.is_empty() || records.is_empty() {
                                                this.toast(
                                                    "暂无可刷新的 PR 记录或缺少 Token。",
                                                    Severity::Info,
                                                    cx,
                                                );
                                                return;
                                            }
                                            let start_root = this.controller.store.root_dir().to_path_buf();
                                            let client = this.controller.git_client.clone();
                                            spawn_tokio_task(
                                                cx,
                                                async move {
                                                    let mut out = Vec::new();
                                                    for rec in records {
                                                        if let Some(num) = rec.pr_number {
                                                            let mut upd = client
                                                                .fetch_pr_status(&cfg_now, &token, num)
                                                                .await?;
                                                            upd.id = rec.id.clone();
                                                            upd.changed_count = rec.changed_count;
                                                            if upd.branch_name.is_empty() {
                                                                upd.branch_name =
                                                                    rec.branch_name.clone();
                                                            }
                                                            out.push(upd);
                                                        }
                                                    }
                                                    Ok(out)
                                                },
                                                move |this, res, cx| match res {
                                                    Ok(list) => {
                                                        if this.controller.store.root_dir()
                                                            != start_root.as_path()
                                                        {
                                                            return;
                                                        }
                                                        let count = list.len();
                                                        for rec in list {
                                                            let _ = this
                                                                .controller
                                                                .store
                                                                .update_contribution_record(rec);
                                                        }
                                                        this.toast(
                                                            format!("已刷新 {count} 条 PR 审核状态。"),
                                                            Severity::Success,
                                                            cx,
                                                        );
                                                    }
                                                    Err(e) => this.toast(
                                                        e.to_string(),
                                                        Severity::Danger,
                                                        cx,
                                                    ),
                                                },
                                            );
                                        })),
                                ),
                        )
                        .when(contributions.is_empty(), |d| {
                            d.child(
                                div()
                                    .p_2()
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(color(HEX_BORDER))
                                    .text_xs()
                                    .text_color(color(HEX_TEXT_SECONDARY))
                                    .child("暂无已提交的 PR 记录。"),
                            )
                        })
                        .children(contributions.into_iter().take(6).map(|rec| {
                            let status_text = match rec.status {
                                ContributionStatus::Submitted => "已提交",
                                ContributionStatus::Open => "审核中",
                                ContributionStatus::Merged => "已合并",
                                ContributionStatus::Closed => "已关闭",
                                ContributionStatus::ExportedLocal => "本地导出",
                            };
                            let status_bg = match rec.status {
                                ContributionStatus::Merged => color(HEX_ANCHOR_TINT),
                                ContributionStatus::Closed => color(HEX_ERROR_TINT),
                                _ => color(HEX_PRIMARY_TINT),
                            };
                            div()
                                .p_2()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(color(HEX_BORDER))
                                .bg(color(0xffffff))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(rec.title),
                                        )
                                        .child(
                                            div()
                                                .font_family(FONT_MONO)
                                                .text_xs()
                                                .text_color(color(HEX_TEXT_SECONDARY))
                                                .truncate()
                                                .child(rec.pr_url),
                                        ),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(status_bg)
                                        .font_family(FONT_MONO)
                                        .text_xs()
                                        .child(status_text),
                                )
                        })),
                ),
        )
        .action({
            let view = cx.entity().clone();
            move |close| {
                Button::new("pr-close", "关闭")
                    .variant(ButtonVariant::Outline)
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.show_pr_modal = false;
                            cx.notify();
                        });
                        close(window, cx);
                    })
            }
        })
        .action({
            let view = cx.entity().clone();
            let busy = self.pr_busy;
            move |_close| {
                Button::new("pr-submit-now", "一键自动 Fork 并提交 PR")
                    .variant(ButtonVariant::Primary)
                    .icon(IconName::GitPullRequest)
                    .loading(busy)
                    .disabled(!can_submit || busy)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            let cfg_now = this.apply_pr_inputs_to_store(cx);
                            let token = cfg_now.token.trim().to_string();
                            let changes = this.controller.store.compute_draft_changes();
                            let dag = this.controller.store_dag.clone();
                            let validation = this.controller.store_validation.clone();
                            if token.is_empty() {
                                this.toast("请先完成 OAuth 授权或填写 Token。", Severity::Danger, cx);
                                return;
                            }
                            if changes.is_empty() {
                                this.toast("当前没有本地草稿变更可提交。", Severity::Warning, cx);
                                return;
                            }
                            let client = this.controller.git_client.clone();
                            let submit_root = this.controller.store.root_dir().to_path_buf();
                            let committed_changes = changes.clone();
                            this.pr_busy = true;
                            this.pr_progress_steps.clear();
                            let (step_tx, mut step_rx) =
                                tokio::sync::mpsc::unbounded_channel();
                            let view_weak = cx.entity().downgrade();
                            cx.spawn(async move |_, cx| {
                                while let Some(steps) = step_rx.recv().await {
                                    let _ = view_weak.update(cx, |w, cx| {
                                        w.pr_progress_steps = steps;
                                        cx.notify();
                                    });
                                }
                            })
                            .detach();

                            spawn_tokio_task(
                                cx,
                                async move {
                                    client
                                        .submit_contribution_pr(
                                            &cfg_now,
                                            &token,
                                            &changes,
                                            &dag,
                                            &validation,
                                            |steps| {
                                                let _ = step_tx.send(steps.to_vec());
                                            },
                                        )
                                        .await
                                },
                                move |this, res, cx| {
                                    this.pr_busy = false;
                                    match res {
                                        Ok(record) => {
                                            let url = record.pr_url.clone();
                                            if this.controller.store.root_dir()
                                                == submit_root.as_path()
                                            {
                                                let _ = this.controller.store.mark_changes_committed(
                                                    record,
                                                    &committed_changes,
                                                );
                                                this.controller.recompute();
                                            } else if let Ok(mut orig_store) =
                                                worldtree_core::WorkspaceStore::open(
                                                    &submit_root,
                                                    None,
                                                )
                                            {
                                                let _ = orig_store.mark_changes_committed(
                                                    record,
                                                    &committed_changes,
                                                );
                                            }
                                            this.toast(
                                                format!("PR 提交成功：{url}"),
                                                Severity::Success,
                                                cx,
                                            );
                                        }
                                        Err(e) => this.toast(e.to_string(), Severity::Danger, cx),
                                    }
                                },
                            );
                            cx.notify();
                        });
                    })
            }
        })
    }
}

fn labeled_input(label: &'static str, state: &gpui::Entity<ely_gpui_component::forms::TextInput>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(HEX_TEXT_SECONDARY))
                .child(label),
        )
        .child(Input::new(state).size(ControlSize::Sm))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserCommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

pub fn validate_http_browser_url(url: &str) -> std::result::Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("浏览器 URL 不能为空。".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("浏览器 URL 包含非法空白或控制字符。".to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("仅允许打开 http:// 或 https:// 协议的网页链接。".to_string());
    }
    if trimmed.contains('"') || trimmed.contains('`') || trimmed.contains('|') {
        return Err("浏览器 URL 包含不安全的命令分隔符。".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn build_open_browser_command_for_os(
    url: &str,
    target_os: &str,
) -> std::result::Result<BrowserCommandSpec, String> {
    let clean_url = validate_http_browser_url(url)?;
    match target_os {
        "windows" => Ok(BrowserCommandSpec {
            program: "rundll32".to_string(),
            args: vec!["url.dll,FileProtocolHandler".to_string(), clean_url],
        }),
        "macos" => Ok(BrowserCommandSpec {
            program: "open".to_string(),
            args: vec![clean_url],
        }),
        _ => Ok(BrowserCommandSpec {
            program: "xdg-open".to_string(),
            args: vec![clean_url],
        }),
    }
}

pub fn build_open_browser_command(url: &str) -> std::result::Result<BrowserCommandSpec, String> {
    build_open_browser_command_for_os(url, std::env::consts::OS)
}

fn open_browser_url(url: &str) -> std::io::Result<()> {
    let spec = build_open_browser_command(url)
        .map_err(|msg| std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))?;
    std::process::Command::new(&spec.program)
        .args(&spec.args)
        .spawn()
        .map(|_| ())
}
