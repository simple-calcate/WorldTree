mod desktop_support;

use desktop_support::{
    collect_rs_files, configure_mock_gitee, configure_mock_github, desktop_crate_dir,
    make_valid_concept, run_worldtree_desktop,
};
use std::fs;
use worldtree_core::{
    CardType, ConceptStatus, DagReport, DeviceCodeInfo, DiffLineKind, WorldTreeError,
    build_dag_report,
};
use worldtree_desktop::{
    DesktopAppController, DesktopConfig, EditorTarget, GraphViewMode, LayoutDirection, MAX_ZOOM,
    MIN_ZOOM, ThemeVariant, ViewportState, compute_graph_layout, detect_bracket_trigger,
    shared_tokio_runtime, theme, verify_no_node_overlap, worldtree_light_palette,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, fixtures_dir, start_stateful_mock_server};

// ============================================================================
// F9 Boundaries: Shell & Workspace Picker (T2-F9-01..05)
// ============================================================================

#[test]
fn t2_f9_01_invalid_or_unreadable_workspace_returns_chinese_error() {
    let tmp = TempWorkspace::blank_root();
    let file_path = tmp.root().join("not_a_directory.txt");
    fs::write(&file_path, "plain file").expect("write dummy file");
    let cfg_path = tmp.root().join("cfg.json");

    let open_err = DesktopAppController::open(Some(&file_path), Some(&cfg_path))
        .err()
        .expect("opening a file as workspace must fail");
    assert!(matches!(open_err, WorldTreeError::InvalidConfig(_)));
    let msg = open_err.to_string();
    assert!(msg.contains("文件") || msg.contains("文件夹"), "{msg}");

    let valid_ws = TempWorkspace::from_seed();
    let mut ctrl =
        DesktopAppController::open(Some(valid_ws.root()), Some(&cfg_path)).expect("open valid ws");
    let switch_err = ctrl
        .switch_workspace(&file_path)
        .expect_err("switching to a file must fail");
    assert!(matches!(switch_err, WorldTreeError::InvalidConfig(_)));

    let cli = run_worldtree_desktop(&[
        "--workspace",
        file_path.to_str().unwrap(),
        "--config",
        cfg_path.to_str().unwrap(),
        "--check",
    ]);
    assert!(!cli.success);
    assert_eq!(cli.status_code, Some(1));
    assert!(cli.stderr.contains("启动失败"), "{}", cli.stderr);
}

#[test]
fn t2_f9_02_empty_workspace_dir_loads_cleanly_without_crash() {
    // (a) Explicitly empty concepts/ & logic/ dirs -> 0 nodes, no panic
    let empty_ws = TempWorkspace::empty();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("empty_cfg.json");

    let ctrl_empty = DesktopAppController::open(Some(empty_ws.root()), Some(&cfg_path))
        .expect("open empty workspace");
    assert_eq!(ctrl_empty.store.concepts().len(), 0);
    assert_eq!(ctrl_empty.store.logic_cards().len(), 0);
    assert!(ctrl_empty.graph_layout.nodes.is_empty());

    let cli_empty = run_worldtree_desktop(&[
        "--workspace",
        empty_ws.root().to_str().unwrap(),
        "--config",
        cfg_path.to_str().unwrap(),
        "--check",
    ]);
    assert!(cli_empty.success, "empty --check failed: {}", cli_empty.stderr);
    assert!(cli_empty.stdout.contains("概念卡片: 0 | 逻辑卡片: 0"), "{}", cli_empty.stdout);

    // (b) Blank dir (no concepts/ or logic/) -> falls back cleanly to embedded seed corpus
    let blank_ws = TempWorkspace::blank_root();
    let cfg_path2 = cfg_dir.root().join("blank_cfg.json");
    let ctrl_blank = DesktopAppController::open(Some(blank_ws.root()), Some(&cfg_path2))
        .expect("open blank workspace");
    assert_eq!(ctrl_blank.store.concepts().len(), 8);
    assert_eq!(ctrl_blank.store.logic_cards().len(), 3);
}

#[test]
fn t2_f9_03_zero_secondary_literal_keybinding_and_uses_ely_secondary_macro() {
    let src_dir = desktop_crate_dir().join("src");
    let rs_files = collect_rs_files(&src_dir);
    assert!(!rs_files.is_empty());

    for file in &rs_files {
        let content = fs::read_to_string(file).expect("read desktop rs file");
        assert!(
            !content.contains("\"secondary-"),
            "forbidden literal \"secondary-\" found in {}",
            file.display()
        );
    }

    let ui_mod = fs::read_to_string(src_dir.join("ui/mod.rs")).expect("read ui/mod.rs");
    assert!(
        ui_mod.contains("secondary!("),
        "expected ely_gpui_component::secondary! macro usage in ui/mod.rs"
    );
}

#[test]
fn t2_f9_04_rapid_workspace_switching_clears_stale_state_and_failed_switch_is_atomic() {
    let ws1 = TempWorkspace::from_seed();
    let ws2 = TempWorkspace::from_fixture("valid_extra");
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl =
        DesktopAppController::open(Some(ws1.root()), Some(&cfg_path)).expect("open ws1");
    ctrl.github_device_code = Some(DeviceCodeInfo {
        device_code: "dev123".to_string(),
        user_code: "ABCD-EFGH".to_string(),
        verification_uri: "https://github.com/login/device".to_string(),
        expires_in: 600,
        interval: 5,
    });
    ctrl.viewport.pan_by(120.0, 80.0);
    ctrl.viewport.set_zoom(1.8);
    ctrl.update_concept_form(|buf| {
        buf.set_definition("临时未保存修改");
    });

    ctrl.switch_workspace(ws2.root()).expect("switch to ws2");
    assert!(ctrl.github_device_code.is_none());
    assert!(ctrl.submit_steps.is_empty());
    assert!(ctrl.last_export_bundle.is_none());
    assert_eq!(ctrl.viewport, ViewportState::default());
    assert!(
        ctrl.focus_id
            .as_deref()
            .is_some_and(|id| id == "signal" || id == "feedback")
    );

    let ws2_canon = fs::canonicalize(ws2.root()).expect("canon ws2");
    let bad_file = cfg_dir.root().join("bad_target");
    fs::write(&bad_file, "file").expect("write bad target");
    let err = ctrl.switch_workspace(&bad_file).expect_err("must fail");
    assert!(matches!(err, WorldTreeError::InvalidConfig(_)));
    let current_canon = fs::canonicalize(ctrl.store.root_dir()).expect("canon current");
    assert_eq!(current_canon, ws2_canon, "failed switch must leave ws2 intact");
}

#[test]
fn t2_f9_05_missing_or_malformed_config_and_light_palette_invariant() {
    let tmp = TempWorkspace::blank_root();
    let missing = tmp.root().join("does_not_exist.json");
    let default_cfg = DesktopConfig::load_or_default(&missing).expect("load missing config");
    assert_eq!(default_cfg.theme_variant, ThemeVariant::ArchivalPaperLight);
    assert!((default_cfg.left_sidebar_width - 250.0).abs() < f32::EPSILON);
    assert!((default_cfg.right_inspector_width - 380.0).abs() < f32::EPSILON);

    let malformed = tmp.root().join("malformed.json");
    fs::write(&malformed, "{ not valid json").expect("write malformed config");
    let err = DesktopConfig::load_or_default(&malformed).expect_err("malformed json must fail");
    assert!(err.to_string().contains("解析桌面配置文件失败"), "{err}");

    let extreme = tmp.root().join("extreme.json");
    fs::write(
        &extreme,
        r#"{"schemaVersion":1,"subtreeHops":99,"leftSidebarWidth":10.0,"rightInspectorWidth":50.0}"#,
    )
    .expect("write extreme config");
    let clamped = DesktopConfig::load_or_default(&extreme).expect("load extreme config");
    assert_eq!(clamped.subtree_hops, 8);
    assert!((clamped.left_sidebar_width - 250.0).abs() < f32::EPSILON);
    assert!((clamped.right_inspector_width - 380.0).abs() < f32::EPSILON);

    let palette = worldtree_light_palette();
    assert!(palette.paper.l > palette.ink.l, "archival paper theme must stay light");
}

// ============================================================================
// F10 Boundaries: Interactive DAG Workbench (T2-F10-01..05)
// ============================================================================

#[test]
fn t2_f10_01_cyclic_graph_highlights_cycles_and_terminates_without_overlap() {
    let ws = TempWorkspace::from_fixture("cycle_abc");
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::GlobalTopology);

    assert_eq!(ctrl.preview_dag.cycles.len(), 1);
    assert_eq!(ctrl.graph_layout.nodes.len(), 3);
    assert!(ctrl.graph_layout.nodes.iter().all(|n| n.is_cyclic));
    assert!(ctrl.graph_layout.edges.iter().all(|e| e.is_cyclic));
    assert!(verify_no_node_overlap(&ctrl.graph_layout));
    assert_eq!(theme::HEX_ERROR, 0xbe123c);
}

#[test]
fn t2_f10_02_empty_graph_renders_empty_state_safely() {
    let empty_dag = DagReport {
        nodes: Default::default(),
        edges: Vec::new(),
        cycles: Vec::new(),
        cyclic_node_ids: Default::default(),
        cyclic_edge_ids: Default::default(),
        red_links: Vec::new(),
        max_depth: 0,
        depth_distribution: Default::default(),
        term_to_node_id: Default::default(),
    };

    for mode in [
        GraphViewMode::Subtree,
        GraphViewMode::GlobalTopology,
        GraphViewMode::RedLinkPool,
    ] {
        let layout = compute_graph_layout(&empty_dag, mode, None, 2, LayoutDirection::LeftToRight);
        assert!(layout.nodes.is_empty());
        assert!(layout.edges.is_empty());
        assert_eq!(layout.layer_count, 0);
        assert!(verify_no_node_overlap(&layout));
    }

    let ws = TempWorkspace::empty();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");
    let ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    assert!(ctrl.graph_layout.nodes.is_empty());
    assert!(matches!(ctrl.editor, EditorTarget::None));
}

#[test]
fn t2_f10_03_redlink_pool_with_zero_redlinks_shows_empty_state() {
    let ws = TempWorkspace::from_fixture("valid_extra");
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    assert!(ctrl.preview_dag.red_links.is_empty());

    ctrl.set_graph_view_mode(GraphViewMode::RedLinkPool);
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    let dag_canvas = fs::read_to_string(desktop_crate_dir().join("src/ui/dag_canvas.rs"))
        .expect("read dag_canvas.rs");
    assert!(dag_canvas.contains("当前无待认领红链"));
}

#[test]
fn t2_f10_04_claiming_existing_or_empty_redlink_behaves_safely() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    let empty_err = ctrl
        .claim_redlink_and_focus("   ")
        .expect_err("empty redlink term must fail");
    assert!(matches!(empty_err, WorldTreeError::ValidationBlocked(_)));

    let first = ctrl.claim_redlink_and_focus("感知").expect("first claim");
    let count_after_first = ctrl.store.concepts().len();

    let second = ctrl.claim_redlink_and_focus("感知").expect("second claim");
    assert_eq!(ctrl.store.concepts().len(), count_after_first);
    assert_eq!(first.id, second.id);
    assert_eq!(ctrl.focus_id.as_deref(), Some(first.id.as_str()));
}

#[test]
fn t2_f10_05_extreme_zoom_bounds_clamped_and_25_node_graph_no_overlap() {
    let mut vp = ViewportState::default();
    vp.zoom_by(1000.0, 500.0, 400.0);
    assert!((vp.zoom - MAX_ZOOM).abs() < f32::EPSILON);

    vp.zoom_by(0.0001, 500.0, 400.0);
    assert!((vp.zoom - MIN_ZOOM).abs() < f32::EPSILON);

    let before = vp;
    vp.zoom_by(f32::NAN, 100.0, 100.0);
    vp.zoom_by(-2.0, 100.0, 100.0);
    vp.pan_by(f32::NAN, f32::INFINITY);
    assert_eq!(vp, before);

    vp.fit_to_bounds(0.0, 0.0, 800.0, 600.0);
    assert_eq!(vp, ViewportState::default());

    let mut concepts = Vec::new();
    for i in 0..28usize {
        let id = format!("node_{i:02}");
        let title = format!("概念{i:02}");
        let (status, def, crit) = if i < 6 {
            (
                ConceptStatus::Anchor,
                format!("基础可观测锚点 {i}。"),
                format!("测量第 {i} 号观测指标。"),
            )
        } else {
            let dep_a = format!("概念{:02}", (i - 1) % i);
            let dep_b = format!("概念{:02}", (i - 3) % i);
            (
                ConceptStatus::Active,
                format!("由 [[{dep_a}]] 与 [[{dep_b}]] 组合形成的派生概念 {i}。"),
                String::new(),
            )
        };
        concepts.push(make_valid_concept(&id, &title, status, &def, &crit));
    }

    let dag = build_dag_report(&concepts, &[]);
    assert!(dag.cycles.is_empty());
    assert_eq!(dag.nodes.len(), 28);

    for dir in [
        LayoutDirection::LeftToRight,
        LayoutDirection::TopToBottom,
        LayoutDirection::BottomToTop,
    ] {
        let layout = compute_graph_layout(&dag, GraphViewMode::GlobalTopology, None, 2, dir);
        assert_eq!(layout.nodes.len(), 28);
        assert!(verify_no_node_overlap(&layout), "overlap on 28-node graph {dir:?}");
    }
}

// ============================================================================
// F11 Boundaries: Dual-Mode Editor & Draft Diff (T2-F11-01..05)
// ============================================================================

#[test]
fn t2_f11_01_cyclic_card_submit_blocked_while_wip_draft_save_allowed() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");
    let export_dir = TempWorkspace::blank_root();

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("change");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("依赖 [[知识]] 才能定义的循环测试变化概念。");
    });

    assert!(!ctrl.preview_dag.cycles.is_empty());
    assert!(!ctrl.preview_validation.can_submit);

    let submit_err = ctrl
        .submit_active_card_check()
        .expect_err("cyclic submit_active_card_check must fail");
    assert!(matches!(submit_err, WorldTreeError::ValidationBlocked(_)));

    // WIP local draft save still succeeds so work isn't lost on crash/restart
    ctrl.save_active_draft().expect("WIP save_active_draft succeeds");
    assert!(
        ctrl.export_jsonl_to_dir(export_dir.root()).is_err(),
        "export must block on cyclic store"
    );
}

#[test]
fn t2_f11_02_invalid_yaml_in_markdown_mode_preserves_form_data() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("knowledge");
    let original_def = match &ctrl.editor {
        EditorTarget::Concept(buf) => buf.card.definition.clone(),
        _ => panic!("expected Concept"),
    };

    let bad_yaml = "---\nid: knowledge\naliases: [unclosed\n---\n\n## 直白定义\n被破坏的定义\n";
    let err = ctrl
        .update_editor_markdown(bad_yaml)
        .expect_err("broken YAML must return error");
    assert!(err.contains("YAML"), "{err}");

    let unclosed_frontmatter =
        fs::read_to_string(fixtures_dir().join("malformed/concepts/bad_yaml.md"))
            .expect("read bad_yaml.md");
    let err2 = ctrl
        .update_editor_markdown(&unclosed_frontmatter)
        .expect_err("unclosed --- must return error");
    assert!(err2.contains("闭合"), "{err2}");

    let EditorTarget::Concept(buf) = &ctrl.editor else {
        panic!("expected Concept");
    };
    assert!(buf.parse_error.is_some());
    assert_eq!(
        buf.card.definition, original_def,
        "structured form data must NOT be wiped by invalid YAML"
    );
}

#[test]
fn t2_f11_03_bracket_trigger_with_no_matches_returns_empty_list() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    let text = "测试输入[[不存在的生僻词xyz";
    let (trigger, items) = ctrl
        .bracket_suggestions(text, text.len())
        .expect("open [[ should trigger");
    assert_eq!(trigger.query, "不存在的生僻词xyz");
    assert!(items.is_empty());
}

#[test]
fn t2_f11_04_single_bracket_and_closed_brackets_do_not_trigger_autocomplete() {
    let s1 = "这是单括号[知识";
    assert!(detect_bracket_trigger(s1, s1.len()).is_none());

    let s2 = "已闭合的[[人]]和更多文本";
    assert!(detect_bracket_trigger(s2, s2.len()).is_none());

    let s3 = "跨行未闭合[[人\n换行之后";
    assert!(detect_bracket_trigger(s3, s3.len()).is_none());

    let s4 = "前缀[[人";
    assert!(detect_bracket_trigger(s4, "前缀".len()).is_none());
}

#[test]
fn t2_f11_05_discarding_draft_restores_original_card_and_clears_diff() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("person");
    let baseline_def = match &ctrl.editor {
        EditorTarget::Concept(buf) => buf.card.definition.clone(),
        _ => panic!("expected Concept"),
    };

    ctrl.update_concept_form(|buf| {
        buf.set_definition("临时改写 [[感知]] 定义，准备撤销。");
    });
    ctrl.save_active_draft().expect("save draft");
    assert_eq!(ctrl.draft_changes().len(), 1);

    let diff_before = ctrl.active_diff().expect("diff before revert");
    assert!(
        diff_before
            .iter()
            .any(|l| matches!(l.kind, DiffLineKind::Added | DiffLineKind::Removed))
    );

    ctrl.revert_card(CardType::Concept, "person")
        .expect("revert person draft");
    assert!(ctrl.draft_changes().is_empty());

    let diff_after = ctrl.active_diff().expect("diff after revert");
    assert!(
        diff_after
            .iter()
            .all(|l| l.kind == DiffLineKind::Same)
    );
    let EditorTarget::Concept(buf) = &ctrl.editor else {
        panic!("expected Concept");
    };
    assert_eq!(buf.card.definition, baseline_def);
}

// ============================================================================
// F12 Boundaries: Auto-PR Modal & Export Panel (T2-F12-01..05)
// ============================================================================

#[test]
fn t2_f12_01_pr_submit_with_zero_drafts_blocked_in_chinese() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, _state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_token");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let err = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect_err("zero draft changes must block PR submit");
    assert!(matches!(err, WorldTreeError::ValidationBlocked(_)));
    assert!(err.to_string().contains("没有需要提交的本地草稿变更"), "{err}");
    assert!(server.requests().is_empty());
}

#[test]
fn t2_f12_02_pr_submit_with_blocking_errors_or_cycles_blocked_before_http() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, _state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_token");

    ctrl.select_concept("change");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("引用 [[知识]] 制造循环依赖。");
    });
    ctrl.save_active_draft().expect("save cyclic WIP draft");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let err = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect_err("cyclic store must block PR submit");
    assert!(matches!(err, WorldTreeError::ValidationBlocked(_)));
    assert!(err.to_string().contains("循环"), "{err}");
    assert!(
        server.requests().is_empty(),
        "no HTTP request should hit remote when validation blocks"
    );
}

#[test]
fn t2_f12_03_missing_auth_token_triggers_chinese_guidance() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, _state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "");

    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力并检查空令牌的生物主体。");
    });
    ctrl.save_active_draft().expect("save valid draft");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let submit_err = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect_err("empty token must fail");
    assert!(matches!(submit_err, WorldTreeError::InvalidConfig(_)));
    assert!(
        submit_err.to_string().contains("Token") || submit_err.to_string().contains("令牌"),
        "{submit_err}"
    );

    let refresh_err = rt
        .block_on(ctrl.refresh_pr_statuses())
        .expect_err("empty token refresh must fail");
    assert!(matches!(refresh_err, WorldTreeError::InvalidConfig(_)));
    assert!(refresh_err.to_string().contains("Token"), "{refresh_err}");
}

#[test]
fn t2_f12_04_gitee_mode_never_calls_device_code_endpoint() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_gitee(&mut ctrl, &server.base_url(), "");

    assert!(ctrl.gitee_notice().contains("Device Flow"));
    let _auth_url = ctrl
        .gitee_authorize_url("http://127.0.0.1:43210/cb", "s1")
        .expect("authorize url");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    rt.block_on(ctrl.exchange_gitee_code("code_123", "http://127.0.0.1:43210/cb"))
        .expect("exchange code");

    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力并提交至 Gitee 的生物主体。");
    });
    ctrl.save_active_draft().expect("save draft");

    let rec = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect("submit Gitee PR");
    assert_eq!(rec.pr_number, Some(42));

    let reqs = server.requests();
    assert!(!reqs.is_empty());
    assert!(
        reqs.iter().all(|r| !r.path.contains("/login/device/code")),
        "Gitee mode must NEVER call GitHub /login/device/code"
    );
    assert!(reqs.iter().any(|r| r.path.contains("/api/v5/")));

    let st = state.lock().expect("lock scenario");
    assert_eq!(st.committed_files.len(), 1);
    assert_eq!(st.committed_files[0].0, "POST");
    assert!(st.committed_files[0].2.get("branch").is_some());
}

#[test]
fn t2_f12_05_export_to_unwritable_or_file_path_returns_io_error() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");
    let bad_out = cfg_dir.root().join("blocking_file");
    fs::write(&bad_out, "occupied as regular file").expect("write blocking file");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    let err = ctrl
        .export_jsonl_to_dir(&bad_out)
        .expect_err("exporting to regular file path must fail");
    assert!(matches!(err, WorldTreeError::Io(_)), "expected Io error, got {err:?}");
}
