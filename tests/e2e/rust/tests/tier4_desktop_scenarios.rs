mod desktop_support;

use desktop_support::{
    configure_mock_github, resolve_worldtree_desktop_bin, run_worldtree_desktop,
};
use serde_json::Value;
use std::fs;
use std::process::Command;
use worldtree_core::{
    CardType, ContributionStatus, DeviceTokenPoll, DiffLineKind, StepStatus,
};
use worldtree_desktop::{
    DesktopAppController, DesktopConfig, EditorMode, GraphViewMode,
    apply_bracket_suggestion, shared_tokio_runtime, theme, verify_no_node_overlap,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, start_stateful_mock_server};

// ============================================================================
// Tier 4 Scenario S7: Desktop GPUI End-to-End Workspace Journey
// ============================================================================

#[test]
fn t4_s7_desktop_gpui_end_to_end_workspace_journey() {
    // 1. Verify binary, dynamic linkage, Stitch tokens, and 3-column workbench proportions
    let bin = resolve_worldtree_desktop_bin();
    assert!(bin.is_file());
    let ldd = Command::new("ldd").arg(&bin).output().expect("ldd");
    assert!(ldd.status.success());
    assert!(!String::from_utf8_lossy(&ldd.stdout).contains("not found"));

    assert_eq!(theme::HEX_CANVAS_BG, 0xf8f6f0);
    assert_eq!(theme::HEX_PRIMARY, 0x1b365d);
    assert_eq!(theme::HEX_ANCHOR, 0x134e4a);
    assert_eq!(theme::HEX_ERROR, 0xbe123c);
    let default_cfg = DesktopConfig::default();
    let center_ratio = (1440.0 - default_cfg.left_sidebar_width - default_cfg.right_inspector_width)
        / 1440.0;
    assert!(center_ratio >= 0.55);

    let ws = TempWorkspace::blank_root();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("desktop_cfg.json");

    let check = run_worldtree_desktop(&[
        "--workspace",
        ws.root().to_str().unwrap(),
        "--config",
        cfg_path.to_str().unwrap(),
        "--check",
    ]);
    assert!(check.success, "--check failed: {}", check.stderr);
    assert!(check.stdout.contains("WorldTree Desktop 自检通过"));

    // 2. Open custom workspace dir & claim red-link "感知"
    let mut ctrl =
        DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open workspace");
    ctrl.switch_workspace(ws.root()).expect("persist workspace choice");
    ctrl.set_graph_view_mode(GraphViewMode::RedLinkPool);
    assert!(ctrl.preview_dag.red_links.iter().any(|r| r.term == "感知"));

    let claimed = ctrl.claim_redlink_and_focus("感知").expect("claim 感知");
    assert_eq!(ctrl.config.graph_view_mode, GraphViewMode::Subtree);

    // 3. Exercise [[ autocomplete + Form <-> Markdown 2-way sync + cycle blocking
    let prompt_text = "主体通过 [[人";
    let (trigger, items) = ctrl
        .bracket_suggestions(prompt_text, prompt_text.len())
        .expect("autocomplete trigger");
    assert!(items.iter().any(|i| i.term == "人"));
    let (completed, _) =
        apply_bracket_suggestion(prompt_text, trigger.start_byte, prompt_text.len(), "人");
    assert_eq!(completed, "主体通过 [[人]]");

    // Inject cycle: 人 -> 感知 -> 人
    ctrl.update_concept_form(|buf| {
        buf.set_definition("由 [[人]] 发起并依赖 [[变化]] 接收外部刺激的功能（周期注入测试）。");
    });
    assert!(!ctrl.preview_dag.cycles.is_empty());
    assert!(!ctrl.preview_validation.can_submit);
    assert!(ctrl.submit_active_card_check().is_err());

    // Save WIP cyclic draft briefly to verify export & PR also block on cycle
    ctrl.save_active_draft().expect("save WIP cyclic draft");
    let blocked_export_dir = TempWorkspace::blank_root();
    let export_err = ctrl
        .export_jsonl_to_dir(blocked_export_dir.root())
        .expect_err("export must block on cycle");
    assert!(export_err.to_string().contains("循环"), "{export_err}");

    let (server, state) = start_stateful_mock_server(MockGitScenario::default());
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_temp");
    let rt = shared_tokio_runtime().expect("tokio runtime");
    assert!(rt.block_on(ctrl.submit_contribution_pr()).is_err());

    // 4. Fix cycle in Markdown mode, add valid boundaries + dialogue, inspect LCS diff
    ctrl.set_editor_mode(EditorMode::Markdown);
    let fixed_md = format!(
        r#"---
id: {}
title: 感知
status: active
aliases:
  - 外部输入接收
---

## 直白定义
生物或传感器接收外部 [[变化]] 并转化为内部状态信号的过程。

## 观测判据
（活跃概念，依赖观测锚点）

## 边界与反例
- [反例] 对恒定不变的环境不产生任何读数差异的静止岩石 | 原因：未响应外部 [[变化]]
- [正例] 热敏电阻在环境温度由 20°C 升至 30°C 时电阻值发生可测下降 | 原因：准确捕获外部 [[变化]]

## 追问与推演
### 分支：感知与内部记忆的区分 | type: disambiguation
- **U**: 仅接收一次外部 [[变化]] 但立刻丢失状态，这还算感知吗？
- **A**: 仍属于单次感知过程，但若要指导后续行为调整则还需要 [[记忆]] 保持历史状态。
"#,
        claimed.id
    );
    ctrl.update_editor_markdown(&fixed_md)
        .expect("fix cycle via markdown");
    assert!(ctrl.preview_dag.cycles.is_empty());
    assert!(ctrl.preview_validation.can_submit);
    ctrl.submit_active_card_check().expect("save valid 感知 draft");

    // Also edit "experience" and then revert it while preserving "感知"
    ctrl.select_concept("experience");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("临时修改经验，稍后单独撤销。");
    });
    ctrl.save_active_draft().expect("save experience draft");
    assert_eq!(ctrl.draft_changes().len(), 2);
    ctrl.revert_card(CardType::Concept, "experience")
        .expect("revert experience");
    assert_eq!(ctrl.draft_changes().len(), 1);

    ctrl.select_concept(&claimed.id);
    let diff = ctrl.active_diff().expect("感知 diff");
    assert!(diff.iter().any(|l| l.kind == DiffLineKind::Added));
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    // 5. Simulate restart and confirm workspace + draft persist
    drop(ctrl);
    let mut restarted =
        DesktopAppController::open(None, Some(&cfg_path)).expect("restart via saved config");
    assert_eq!(restarted.draft_changes().len(), 1);
    assert_eq!(restarted.draft_changes()[0].card_id, claimed.id);

    // 6. Export 4 JSONL files + stats
    let export_dir = TempWorkspace::blank_root();
    let stats = restarted
        .export_jsonl_to_dir(export_dir.root())
        .expect("export JSONL bundle");
    assert!(stats.merged_samples >= 30);
    for file in [
        "concepts_qa.jsonl",
        "recursive_dialogues.jsonl",
        "logic_reasoning.jsonl",
        "dataset_merged.jsonl",
        "export_stats.json",
    ] {
        assert!(export_dir.root().join(file).is_file(), "missing {file}");
    }
    let merged_raw = fs::read_to_string(export_dir.root().join("dataset_merged.jsonl")).unwrap();
    assert!(merged_raw.contains("热敏电阻"));
    let first_sample: Value =
        serde_json::from_str(merged_raw.lines().next().unwrap()).expect("valid jsonl sample");
    assert!(first_sample["messages"].is_array());

    // 7. Complete GitHub Device Flow -> Auto-PR -> PR status poll -> persistence across restart
    configure_mock_github(&mut restarted, &server.base_url(), "");
    let dev = rt
        .block_on(restarted.start_github_device_flow())
        .expect("device flow start");
    assert_eq!(dev.user_code, "WT88-2026");
    let poll = rt
        .block_on(restarted.poll_github_device_flow())
        .expect("device flow poll");
    assert!(matches!(poll, DeviceTokenPoll::Authorized { .. }));

    let pr_record = rt
        .block_on(restarted.submit_contribution_pr())
        .expect("submit Auto-PR");
    assert_eq!(pr_record.status, ContributionStatus::Submitted);
    assert!(restarted.submit_steps.iter().all(|s| s.status == StepStatus::Done));
    assert!(restarted.draft_changes().is_empty());

    {
        let mut st = state.lock().expect("lock scenario");
        st.pr_state = "closed".to_string();
        st.pr_merged = true;
    }
    let refreshed = rt
        .block_on(restarted.refresh_pr_statuses())
        .expect("refresh PR status");
    assert_eq!(refreshed[0].status, ContributionStatus::Merged);
    drop(restarted);

    let after_pr_restart =
        DesktopAppController::open(None, Some(&cfg_path)).expect("restart after PR");
    assert_eq!(after_pr_restart.store.contributions().len(), 1);
    assert_eq!(
        after_pr_restart.store.contributions()[0].status,
        ContributionStatus::Merged
    );
}
