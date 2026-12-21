mod desktop_support;

use desktop_support::{configure_mock_github, make_valid_concept};
use std::fs;
use worldtree_core::{
    CardType, ConceptStatus, ContributionStatus, serialize_concept_markdown,
};
use worldtree_desktop::{
    DesktopAppController, DesktopConfig, EditorMode, EditorTarget, GraphViewMode,
    apply_bracket_suggestion, shared_tokio_runtime, verify_no_node_overlap,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, start_stateful_mock_server};

// ============================================================================
// Tier 3 Pairwise Desktop Combinations: T3-09 .. T3-12
// ============================================================================

#[test]
fn t3_09_f9_f10_workspace_picker_recomputes_subtree_and_global_topology() {
    let ws1 = TempWorkspace::from_seed();
    let ws2 = TempWorkspace::empty();

    let cards = [
        make_valid_concept("a0", "物理测量", ConceptStatus::Anchor, "基准可观测记录。", "读数大于零。"),
        make_valid_concept("a1", "原始信号", ConceptStatus::Active, "基于 [[物理测量]] 的信号。", ""),
        make_valid_concept("a2", "特征提取", ConceptStatus::Active, "对 [[原始信号]] 与 [[未定义滤波]] 抽取。", ""),
        make_valid_concept("a3", "状态判别", ConceptStatus::Active, "依据 [[特征提取]] 归类。", ""),
        make_valid_concept("a4", "决策规则", ConceptStatus::Active, "基于 [[状态判别]] 产生动作。", ""),
    ];
    for card in &cards {
        ws2.write_concept(&format!("{}.md", card.id), &serialize_concept_markdown(card));
    }

    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws1.root()), Some(&cfg_path)).expect("open ws1");
    assert_eq!(ctrl.store.concepts().len(), 8);

    ctrl.switch_workspace(ws2.root()).expect("switch to ws2");
    let cfg_loaded = DesktopConfig::load_or_default(&cfg_path).expect("reload config");
    assert_eq!(
        cfg_loaded.workspace_dir,
        Some(fs::canonicalize(ws2.root()).unwrap())
    );

    ctrl.select_concept("a4");
    ctrl.set_graph_view_mode(GraphViewMode::Subtree);
    ctrl.set_subtree_hops(2);
    assert!(ctrl.graph_layout.nodes.iter().any(|n| n.id == "a4" && n.is_focused));
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    ctrl.set_graph_view_mode(GraphViewMode::GlobalTopology);
    assert_eq!(ctrl.preview_dag.max_depth, 4);
    assert_eq!(ctrl.graph_layout.nodes.len(), 6);
    assert_eq!(ctrl.preview_dag.red_links.len(), 1);
    assert_eq!(ctrl.preview_dag.red_links[0].term, "未定义滤波");
    assert!(verify_no_node_overlap(&ctrl.graph_layout));
}

#[test]
fn t3_10_f10_f11_redlink_claim_autocomplete_and_live_recompute() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::RedLinkPool);
    assert!(ctrl.preview_dag.red_links.iter().any(|r| r.term == "感知"));

    ctrl.claim_redlink_and_focus("感知").expect("claim 感知");
    assert_eq!(ctrl.config.graph_view_mode, GraphViewMode::Subtree);

    let prefix = "主体接收 [[变";
    let (trigger, items) = ctrl
        .bracket_suggestions(prefix, prefix.len())
        .expect("autocomplete trigger");
    assert!(items.iter().any(|i| i.term == "变化"));

    let (inserted, _) = apply_bracket_suggestion(prefix, trigger.start_byte, prefix.len(), "变化");
    assert_eq!(inserted, "主体接收 [[变化]]");

    ctrl.update_concept_form(|buf| {
        buf.set_definition(format!("{inserted} 并产生可观测神经信号响应的基础功能。"));
        buf.update_example(
            0,
            worldtree_core::ExampleKind::Negative,
            "无法检测外部物理变化的封闭石块".to_string(),
            "缺少输入通道".to_string(),
        );
        buf.add_example(worldtree_core::ExampleKind::Positive);
        let idx = buf.card.examples.len() - 1;
        buf.update_example(
            idx,
            worldtree_core::ExampleKind::Positive,
            "光敏传感器将光照变化转换为电信号".to_string(),
            "响应外部物理变化".to_string(),
        );
    });

    assert!(
        !ctrl.preview_dag.red_links.iter().any(|r| r.term == "感知"),
        "claimed redlink should no longer appear in red_links"
    );
    let perception_node = ctrl
        .preview_dag
        .nodes
        .values()
        .find(|n| n.title == "感知")
        .expect("感知 node in preview_dag");
    assert_eq!(perception_node.depth, 1);
    assert!(verify_no_node_overlap(&ctrl.graph_layout));
}

#[test]
fn t3_11_f11_f12_editor_fixes_cycle_unlocks_pr_and_updates_history() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_pair_token");

    ctrl.select_concept("change");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("同一观测对象依托 [[知识]] 出现的可测量差异。");
    });
    assert!(!ctrl.preview_dag.cycles.is_empty());
    assert!(!ctrl.preview_validation.can_submit);
    assert!(ctrl.submit_active_card_check().is_err());

    ctrl.set_editor_mode(EditorMode::Markdown);
    let fixed_md = match &ctrl.editor {
        EditorTarget::Concept(buf) => buf
            .markdown_source
            .replace("依托 [[知识]] 出现的可测量差异", "在两个不同时间点下的可测量属性差异（已解除闭环）"),
        _ => panic!("expected Concept"),
    };
    ctrl.update_editor_markdown(&fixed_md)
        .expect("update fixed markdown");

    assert!(ctrl.preview_dag.cycles.is_empty());
    assert!(ctrl.preview_validation.can_submit);
    ctrl.submit_active_card_check().expect("valid card check + save");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let rec = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect("submit unlocked PR");
    assert_eq!(rec.status, ContributionStatus::Submitted);

    {
        let mut st = state.lock().expect("lock state");
        st.pr_state = "closed".to_string();
        st.pr_merged = true;
    }

    let refreshed = rt.block_on(ctrl.refresh_pr_statuses()).expect("refresh");
    assert_eq!(refreshed[0].status, ContributionStatus::Merged);
    assert_eq!(ctrl.store.contributions()[0].status, ContributionStatus::Merged);
}

#[test]
fn t3_12_f6_f11_f12_draft_diff_export_revert_single_and_reexport() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");
    let out1 = TempWorkspace::blank_root();
    let out2 = TempWorkspace::blank_root();

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");

    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力的生物主体（保留草稿标记_ALPHA）。");
    });
    ctrl.save_active_draft().expect("save person draft");

    ctrl.select_concept("experience");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("[[人]] 对 [[环境]] [[变化]] 的可复用历史记录（待撤销草稿标记_BETA）。");
    });
    ctrl.save_active_draft().expect("save experience draft");

    assert_eq!(ctrl.draft_changes().len(), 2);
    let diff = ctrl.active_diff().expect("experience diff");
    assert!(diff.iter().any(|l| l.text.contains("待撤销草稿标记_BETA")));
    let (path, before, after) = ctrl.active_diff_texts().expect("diff texts");
    assert_eq!(path, "concepts/experience.md");
    assert!(!before.contains("待撤销草稿标记_BETA"));
    assert!(after.contains("待撤销草稿标记_BETA"));

    ctrl.export_jsonl_to_dir(out1.root()).expect("export 1");
    let qa1 = fs::read_to_string(out1.root().join("concepts_qa.jsonl")).expect("read qa1");
    assert!(qa1.contains("保留草稿标记_ALPHA"));
    assert!(qa1.contains("待撤销草稿标记_BETA"));

    ctrl.revert_card(CardType::Concept, "experience")
        .expect("revert experience only");
    assert_eq!(ctrl.draft_changes().len(), 1);
    assert_eq!(ctrl.draft_changes()[0].card_id, "person");

    ctrl.export_jsonl_to_dir(out2.root()).expect("export 2");
    let qa2 = fs::read_to_string(out2.root().join("concepts_qa.jsonl")).expect("read qa2");
    assert!(qa2.contains("保留草稿标记_ALPHA"));
    assert!(!qa2.contains("待撤销草稿标记_BETA"));
}
