mod desktop_support;

use desktop_support::{
    configure_mock_gitee, configure_mock_github, desktop_crate_dir, resolve_worldtree_desktop_bin,
    run_worldtree_desktop,
};
use serde_json::Value;
use std::fs;
use std::process::Command;
use worldtree_core::{
    CardType, ConceptStatus, ContributionStatus, DeviceTokenPoll, DiffLineKind, DraftAction,
    ExampleKind, GITEE_NO_DEVICE_FLOW_NOTICE, LogicType, StepStatus, parse_concept_markdown,
};
use worldtree_desktop::{
    DesktopAppController, DesktopConfig, EditorMode, EditorTarget, GraphViewMode, LayoutDirection,
    MAX_ZOOM, MIN_ZOOM, SuggestionKind, ThemeVariant, ViewportState, apply_bracket_suggestion,
    shared_tokio_runtime, theme, verify_no_node_overlap, worldtree_light_palette,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, repo_root, start_stateful_mock_server};

// ============================================================================
// F9: Desktop GPUI Shell & Workspace Picker (T1-F9-01..05)
// ============================================================================

#[test]
fn t1_f9_01_desktop_compiles_cleanly() {
    let root = repo_root();
    let out = Command::new("/usr/bin/cargo")
        .args(["build", "-p", "worldtree-desktop", "--offline"])
        .current_dir(&root)
        .env(
            "PATH",
            format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default()),
        )
        .env("RUSTC", "/usr/bin/rustc")
        .output()
        .expect("run cargo build -p worldtree-desktop");
    assert!(
        out.status.success(),
        "cargo build -p worldtree-desktop failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let bin = resolve_worldtree_desktop_bin();
    assert!(bin.is_file(), "worldtree-desktop binary missing at {}", bin.display());

    let help = run_worldtree_desktop(&["--help"]);
    assert!(help.success, "--help failed: {}", help.stderr);
    assert!(help.stdout.contains("--workspace"));
    assert!(help.stdout.contains("--config"));
    assert!(help.stdout.contains("--check"));
}

#[test]
fn t1_f9_02_links_ely_gpui_and_platform_features() {
    let root = repo_root();
    let manifest = fs::read_to_string(desktop_crate_dir().join("Cargo.toml"))
        .expect("read crates/worldtree-desktop/Cargo.toml");
    assert!(manifest.contains("ely-gpui-component"));
    assert!(manifest.contains("gpui-pre"));
    assert!(manifest.contains("gpui-pre-platform"));
    assert!(manifest.contains("font-kit"));
    assert!(manifest.contains("wayland"));
    assert!(manifest.contains("x11"));

    let path_env = format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default());

    let plat_tree = Command::new("/usr/bin/cargo")
        .args([
            "tree",
            "-p",
            "worldtree-desktop",
            "--offline",
            "-i",
            "gpui-pre-platform",
            "-f",
            "{p} [{f}]",
        ])
        .current_dir(&root)
        .env("PATH", &path_env)
        .env("RUSTC", "/usr/bin/rustc")
        .output()
        .expect("run cargo tree for gpui-pre-platform");
    assert!(
        plat_tree.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&plat_tree.stderr)
    );
    let plat_stdout = String::from_utf8_lossy(&plat_tree.stdout);
    assert!(plat_stdout.contains("gpui-pre-platform v0.3.15"), "{plat_stdout}");
    assert!(plat_stdout.contains("font-kit"), "{plat_stdout}");
    assert!(plat_stdout.contains("wayland"), "{plat_stdout}");
    assert!(plat_stdout.contains("x11"), "{plat_stdout}");

    let ely_tree = Command::new("/usr/bin/cargo")
        .args([
            "tree",
            "-p",
            "worldtree-desktop",
            "--offline",
            "-i",
            "ely-gpui-component",
            "-f",
            "{p}",
        ])
        .current_dir(&root)
        .env("PATH", &path_env)
        .env("RUSTC", "/usr/bin/rustc")
        .output()
        .expect("run cargo tree for ely-gpui-component");
    assert!(ely_tree.status.success());
    let ely_stdout = String::from_utf8_lossy(&ely_tree.stdout);
    assert!(ely_stdout.contains("ely-gpui-component v0.2.0"), "{ely_stdout}");

    for forbidden in ["libgit2-sys", "git2", "openssl-sys"] {
        let chk = Command::new("/usr/bin/cargo")
            .args(["tree", "-p", "worldtree-desktop", "--offline", "-i", forbidden])
            .current_dir(&root)
            .env("PATH", &path_env)
            .env("RUSTC", "/usr/bin/rustc")
            .output()
            .expect("run cargo tree forbidden check");
        let stdout = String::from_utf8_lossy(&chk.stdout);
        assert!(
            !chk.status.success() || !stdout.contains(forbidden),
            "forbidden crate {forbidden} found in worldtree-desktop:\n{stdout}"
        );
    }

    let bin = resolve_worldtree_desktop_bin();
    let ldd = Command::new("ldd")
        .arg(&bin)
        .output()
        .expect("run ldd on worldtree-desktop");
    assert!(ldd.status.success(), "ldd failed");
    let ldd_out = String::from_utf8_lossy(&ldd.stdout);
    assert!(
        !ldd_out.contains("not found"),
        "unresolved shared libraries in worldtree-desktop:\n{ldd_out}"
    );
    assert!(ldd_out.contains("libxkbcommon"), "expected xkbcommon linkage:\n{ldd_out}");
}

#[test]
fn t1_f9_03_workspace_picker_persists_and_loads_custom_dir() {
    let ws1 = TempWorkspace::from_seed();
    let ws2 = TempWorkspace::from_fixture("valid_extra");
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("desktop_config.json");

    let mut ctrl =
        DesktopAppController::open(Some(ws1.root()), Some(&cfg_path)).expect("open ws1");
    assert_eq!(ctrl.store.concepts().len(), 8);
    assert_eq!(ctrl.store.logic_cards().len(), 3);

    ctrl.switch_workspace(ws2.root()).expect("switch to ws2");
    assert_eq!(ctrl.store.concepts().len(), 2);
    assert_eq!(ctrl.store.logic_cards().len(), 5);

    let ws2_canon = fs::canonicalize(ws2.root()).expect("canonicalize ws2");
    assert_eq!(ctrl.config.workspace_dir.as_ref(), Some(&ws2_canon));
    assert!(ctrl.config.recent_workspaces.contains(&ws2_canon));
    drop(ctrl);

    let loaded_cfg = DesktopConfig::load_or_default(&cfg_path).expect("reload config");
    assert_eq!(loaded_cfg.workspace_dir.as_ref(), Some(&ws2_canon));

    let resumed = DesktopAppController::open(None, Some(&cfg_path)).expect("resume ws2");
    assert_eq!(resumed.store.concepts().len(), 2);
    assert!(resumed.store.concepts().iter().any(|c| c.id == "signal"));

    let check = run_worldtree_desktop(&[
        "--workspace",
        ws2.root().to_str().unwrap(),
        "--config",
        cfg_path.to_str().unwrap(),
        "--check",
    ]);
    assert!(check.success, "--check on ws2 failed: {}", check.stderr);
    assert!(check.stdout.contains("概念卡片: 2 | 逻辑卡片: 5"), "{}", check.stdout);
}

#[test]
fn t1_f9_04_stitch_archival_palette_fonts_radii_and_workbench_geometry() {
    assert_eq!(theme::HEX_CANVAS_BG, 0xf8f6f0);
    assert_eq!(theme::HEX_CANVAS_DOT, 0xe2e8f0);
    assert!((theme::CANVAS_DOT_SPACING - 24.0).abs() < f32::EPSILON);
    assert_eq!(theme::HEX_SURFACE, 0xf9f9ff);
    assert_eq!(theme::HEX_PANEL, 0xffffff);
    assert_eq!(theme::HEX_BORDER, 0xe2e8f0);
    assert_eq!(theme::HEX_BORDER_STRONG, 0xcbd5e1);
    assert_eq!(theme::HEX_PRIMARY, 0x1b365d);
    assert_eq!(theme::HEX_PRIMARY_DEEP, 0x002046);
    assert_eq!(theme::HEX_PRIMARY_TINT, 0xeff6ff);
    assert_eq!(theme::HEX_ANCHOR, 0x134e4a);
    assert_eq!(theme::HEX_ANCHOR_MID, 0x316763);
    assert_eq!(theme::HEX_ANCHOR_TINT, 0xf0fdf4);
    assert_eq!(theme::HEX_ERROR, 0xbe123c);
    assert_eq!(theme::HEX_ERROR_DEEP, 0xba1a1a);
    assert_eq!(theme::HEX_ERROR_TINT, 0xfff1f2);
    assert_eq!(theme::HEX_TEXT_PRIMARY, 0x111c2d);
    assert_eq!(theme::HEX_TEXT_SECONDARY, 0x44474e);

    assert_eq!(theme::FONT_HEADLINE, "Newsreader");
    assert_eq!(theme::FONT_UI, "Inter");
    assert_eq!(theme::FONT_MONO, "JetBrains Mono");
    assert!((theme::RADIUS_PANEL - 4.0).abs() < f32::EPSILON);
    assert!((theme::RADIUS_OVERLAY - 8.0).abs() < f32::EPSILON);

    let palette = worldtree_light_palette();
    assert_eq!(palette.paper, theme::color(theme::HEX_CANVAS_BG));
    assert_eq!(palette.surface, theme::color(theme::HEX_PANEL));
    assert_eq!(palette.bg, theme::color(theme::HEX_SURFACE));
    assert_eq!(palette.accent, theme::color(theme::HEX_PRIMARY));
    assert_eq!(palette.success, theme::color(theme::HEX_ANCHOR_MID));
    assert_eq!(palette.danger, theme::color(theme::HEX_ERROR));
    assert_eq!(palette.fg, theme::color(theme::HEX_TEXT_PRIMARY));

    let cfg = DesktopConfig::default();
    assert_eq!(cfg.theme_variant, ThemeVariant::ArchivalPaperLight);
    assert!((cfg.left_sidebar_width - 250.0).abs() < f32::EPSILON);
    assert!((cfg.right_inspector_width - 380.0).abs() < f32::EPSILON);

    let default_window_w = 1440.0_f32;
    let center_ratio =
        (default_window_w - cfg.left_sidebar_width - cfg.right_inspector_width) / default_window_w;
    assert!(
        center_ratio >= 0.55,
        "center DAG canvas width ratio must be >= 55%, got {center_ratio:.4}"
    );

    let main_rs = fs::read_to_string(desktop_crate_dir().join("src/main.rs"))
        .expect("read desktop main.rs");
    assert!(main_rs.contains("Mode::Light"));
    assert!(main_rs.contains("1440.0"));
    assert!(main_rs.contains("900.0"));

    let ui_mod = fs::read_to_string(desktop_crate_dir().join("src/ui/mod.rs"))
        .expect("read desktop ui/mod.rs");
    assert!(ui_mod.contains("FocusScope::new(&self.focus).root()"));
}

#[test]
fn t1_f9_05_clean_startup_health_check_and_restart_roundtrip() {
    let ws = TempWorkspace::blank_root();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let check = run_worldtree_desktop(&[
        "--workspace",
        ws.root().to_str().unwrap(),
        "--config",
        cfg_path.to_str().unwrap(),
        "--check",
    ]);
    assert!(check.success, "--check failed: {}", check.stderr);
    assert!(check.stdout.contains("WorldTree Desktop 自检通过"), "{}", check.stdout);
    assert!(check.stdout.contains("概念卡片: 8 | 逻辑卡片: 3"), "{}", check.stdout);
    assert!(check.stdout.contains("节点无重叠: 是"), "{}", check.stdout);
    assert!(check.stdout.contains("闭环数量: 0 | 阻断错误: 0"), "{}", check.stdout);

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path))
        .expect("open controller after --check");
    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力并能持久化重启测试的主体。");
    });
    ctrl.save_active_draft().expect("save draft");
    drop(ctrl);

    let reopened =
        DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("reopen controller");
    let person = reopened
        .store
        .concepts()
        .iter()
        .find(|c| c.id == "person")
        .expect("person card");
    assert!(person.definition.contains("持久化重启测试"));
}

// ============================================================================
// F10: Desktop Interactive DAG Workbench (T1-F10-01..05)
// ============================================================================

#[test]
fn t1_f10_01_subtree_view_expands_and_collapses_hops() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::Subtree);
    ctrl.select_concept("knowledge");

    ctrl.set_subtree_hops(1);
    let nodes_hop1 = ctrl.graph_layout.nodes.len();
    assert!(nodes_hop1 >= 2);
    assert!(verify_no_node_overlap(&ctrl.graph_layout));
    assert!(
        ctrl.graph_layout
            .nodes
            .iter()
            .any(|n| n.id == "knowledge" && n.is_focused)
    );

    ctrl.set_subtree_hops(3);
    let nodes_hop3 = ctrl.graph_layout.nodes.len();
    assert!(
        nodes_hop3 > nodes_hop1,
        "expanding hops from 1 to 3 should include deeper ancestors ({nodes_hop1} -> {nodes_hop3})"
    );
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    ctrl.set_subtree_hops(1);
    assert_eq!(ctrl.graph_layout.nodes.len(), nodes_hop1);
}

#[test]
fn t1_f10_02_global_topological_view_layers_and_non_overlapping_layout() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::GlobalTopology);

    assert_eq!(ctrl.graph_layout.nodes.len(), 11);
    assert!(ctrl.graph_layout.layer_count >= 4);

    for dir in [
        LayoutDirection::LeftToRight,
        LayoutDirection::TopToBottom,
        LayoutDirection::BottomToTop,
    ] {
        ctrl.set_layout_direction(dir);
        assert!(
            verify_no_node_overlap(&ctrl.graph_layout),
            "node overlap detected for direction {dir:?}"
        );
        for edge in &ctrl.graph_layout.edges {
            if edge.is_cyclic {
                continue;
            }
            let from_node = ctrl
                .graph_layout
                .nodes
                .iter()
                .find(|n| n.id == edge.from_id)
                .unwrap();
            let to_node = ctrl
                .graph_layout
                .nodes
                .iter()
                .find(|n| n.id == edge.to_id)
                .unwrap();
            if from_node.depth < to_node.depth {
                match dir {
                    LayoutDirection::LeftToRight => assert!(from_node.x < to_node.x),
                    LayoutDirection::TopToBottom => assert!(from_node.y < to_node.y),
                    LayoutDirection::BottomToTop => assert!(from_node.y > to_node.y),
                }
            }
        }
    }
}

#[test]
fn t1_f10_03_redlink_pool_sorted_desc_with_dashed_error_semantics_and_legend() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::RedLinkPool);

    let red_links = &ctrl.preview_dag.red_links;
    assert_eq!(red_links.len(), 3);
    assert!(
        red_links
            .windows(2)
            .all(|w| w[0].citation_count >= w[1].citation_count),
        "red_links must be sorted descending by citation count"
    );
    assert_eq!(red_links[0].term, "行动");
    assert!(red_links[0].citation_count >= 2);
    assert!(ctrl.graph_layout.nodes.iter().any(|n| n.is_red_link));
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    let dag_canvas_rs = fs::read_to_string(desktop_crate_dir().join("src/ui/dag_canvas.rs"))
        .expect("read dag_canvas.rs");
    assert!(dag_canvas_rs.contains("border_dashed()"));
    assert!(dag_canvas_rs.contains("HEX_ERROR"));
    assert!(dag_canvas_rs.contains("L0 观测锚点"));
    assert!(dag_canvas_rs.contains("zoom_by"));
    assert!(dag_canvas_rs.contains("fit_viewport"));
}

#[test]
fn t1_f10_04_viewport_pan_zoom_fit_and_reset_without_nan() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.viewport.pan_by(40.0, -25.0);
    assert!((ctrl.viewport.pan_x - 40.0).abs() < f32::EPSILON);
    assert!((ctrl.viewport.pan_y - (-25.0)).abs() < f32::EPSILON);

    ctrl.viewport.zoom_by(1.5, 400.0, 300.0);
    assert!((ctrl.viewport.zoom - 1.5).abs() < 1e-4);
    assert!(ctrl.viewport.pan_x.is_finite() && ctrl.viewport.pan_y.is_finite());

    let (sx, sy) = ctrl.viewport.to_screen(120.0, 85.0);
    let (wx, wy) = ctrl.viewport.to_world(sx, sy);
    assert!((wx - 120.0).abs() < 1e-3);
    assert!((wy - 85.0).abs() < 1e-3);

    ctrl.fit_viewport(900.0, 600.0);
    assert!(ctrl.viewport.zoom >= MIN_ZOOM && ctrl.viewport.zoom <= MAX_ZOOM);
    assert!(ctrl.viewport.pan_x.is_finite() && ctrl.viewport.pan_y.is_finite());

    ctrl.viewport.reset();
    assert_eq!(ctrl.viewport, ViewportState::default());
}

#[test]
fn t1_f10_05_claiming_redlink_prefills_new_concept_draft_and_switches_to_subtree() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.set_graph_view_mode(GraphViewMode::RedLinkPool);

    let claimed = ctrl.claim_redlink_and_focus("行动").expect("claim 行动");
    assert_eq!(claimed.title, "行动");
    assert_eq!(ctrl.focus_id.as_deref(), Some(claimed.id.as_str()));
    assert_eq!(ctrl.config.graph_view_mode, GraphViewMode::Subtree);
    assert_eq!(ctrl.editor_mode, EditorMode::Form);

    match &ctrl.editor {
        EditorTarget::Concept(buf) => {
            assert_eq!(buf.card.title, "行动");
            assert_eq!(buf.card.id, claimed.id);
        }
        other => panic!("expected Concept editor target, got {other:?}"),
    }
    assert!(
        !ctrl.preview_dag.red_links.iter().any(|r| r.term == "行动"),
        "claimed redlink should leave red_links pool"
    );
}

// ============================================================================
// F11: Desktop Dual-Mode Editor & Draft Diff (T1-F11-01..05)
// ============================================================================

#[test]
fn t1_f11_01_guided_form_edits_serialize_to_synced_markdown() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_aliases_csv("认知主体, 观察者");
        buf.set_definition("通过 [[感知]]、[[记忆]] 与 [[行动]] 进行闭环适应的物理主体。");
        buf.add_example(ExampleKind::Positive);
        let last_idx = buf.card.examples.len() - 1;
        buf.update_example(
            last_idx,
            ExampleKind::Positive,
            "记录温度并在下次避开热源的主体".to_string(),
            "包含感知与记忆反馈".to_string(),
        );
    });

    let EditorTarget::Concept(buf) = &ctrl.editor else {
        panic!("expected Concept editor");
    };
    assert!(buf.parse_error.is_none());
    assert!(buf.markdown_source.contains("观察者"));
    assert!(buf.markdown_source.contains("物理主体"));

    let reparsed = parse_concept_markdown(&buf.markdown_source, Some(&buf.card.id))
        .expect("reparse serialized markdown");
    assert_eq!(reparsed.title, buf.card.title);
    assert_eq!(reparsed.aliases, buf.card.aliases);
    assert_eq!(reparsed.definition, buf.card.definition);
}

#[test]
fn t1_f11_02_markdown_source_edits_parse_back_to_form_realtime() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("experience");
    ctrl.set_editor_mode(EditorMode::Markdown);

    let edited_md = r#"---
id: experience
title: 经验
status: active
aliases:
  - 历史记录
---

## 直白定义
[[人]] 在与 [[环境]] 互动并感知 [[变化]] 后，通过 [[稳定]] 规律保留下来的历史条件预期。

## 观测判据
（活跃概念）

## 边界与反例
- [反例] 随机猜测且不随新观测调整的念头 | 原因：未依赖 [[变化]] 反馈
- [正例] 根据多次阴天观测调高携带雨具概率的记录 | 原因：关联历史 [[变化]] 与 [[环境]]

## 追问与推演
### 分支：经验更新 | type: boundary_probe
- **U**: 新反例出现时经验如何调整？
- **A**: 根据新增 [[变化]] 修正条件预期。
"#;

    ctrl.update_editor_markdown(edited_md)
        .expect("sync markdown back to form");

    let EditorTarget::Concept(buf) = &ctrl.editor else {
        panic!("expected Concept editor");
    };
    assert!(buf.parse_error.is_none());
    assert_eq!(buf.card.aliases, vec!["历史记录".to_string()]);
    assert!(buf.card.definition.contains("条件预期"));
    assert!(buf.card.definition.contains("[[稳定]]"));
    assert!(
        ctrl.preview_dag
            .edges
            .iter()
            .any(|e| e.source == "experience" && e.target == "stability")
    );
}

#[test]
fn t1_f11_03_bracket_autocomplete_filters_concepts_and_redlinks_and_inserts() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("knowledge");

    let text = "通过[[经";
    let (trigger, items) = ctrl
        .bracket_suggestions(text, text.len())
        .expect("trigger for [[经");
    assert_eq!(trigger.query, "经");
    assert!(items.iter().any(|i| i.term == "经验" && i.kind == SuggestionKind::Concept));

    let text_anchor = "通过[[变";
    let (_, anchor_items) = ctrl
        .bracket_suggestions(text_anchor, text_anchor.len())
        .expect("trigger for [[变");
    assert!(
        anchor_items
            .iter()
            .any(|i| i.term == "变化" && i.kind == SuggestionKind::Anchor)
    );

    let text_red = "通过[[感";
    let (_, red_items) = ctrl
        .bracket_suggestions(text_red, text_red.len())
        .expect("trigger for [[感");
    assert!(
        red_items
            .iter()
            .any(|i| i.term == "感知" && i.kind == SuggestionKind::RedLink)
    );

    let pipe_text = "通过[[经|别名";
    let (_, pipe_items) = ctrl
        .bracket_suggestions(pipe_text, pipe_text.len())
        .expect("trigger for [[经|别名");
    assert!(pipe_items.iter().any(|i| i.term == "经验"));

    let (applied, new_caret) = apply_bracket_suggestion(text, trigger.start_byte, text.len(), "经验");
    assert_eq!(applied, "通过[[经验]]");
    assert_eq!(new_caret, applied.len());
}

#[test]
fn t1_f11_04_live_qa_reports_missing_fields_redlinks_cycles_and_blocks_cyclic_submit() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.select_concept("person");

    // 1. Add cyclic dependency + new redlink in live editor
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[知识]] 与 [[新增红链词]] 能力的认知主体。");
    });
    assert!(!ctrl.preview_dag.cycles.is_empty(), "expected cycle 知识->人->知识");
    assert!(!ctrl.preview_validation.can_submit);
    assert!(
        ctrl.preview_dag
            .red_links
            .iter()
            .any(|r| r.term == "新增红链词")
    );
    let cycle_err = ctrl
        .submit_active_card_check()
        .expect_err("cyclic card submit must be blocked");
    assert!(cycle_err.to_string().contains("循环"), "{cycle_err}");

    // 2. Anchor missing observable criterion must produce validation error
    ctrl.new_concept("无判据锚点");
    ctrl.update_concept_form(|buf| {
        buf.set_status(ConceptStatus::Anchor);
        buf.set_definition("没有可观测判据的锚点定义。");
        buf.set_anchor_criterion("");
    });
    assert!(!ctrl.preview_validation.can_submit);
    assert!(ctrl.preview_validation.error_count > 0);
}

#[test]
fn t1_f11_05_logic_editor_draft_diff_viewer_and_revert_actions() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    ctrl.new_logic("知识稳定性推导");
    ctrl.update_logic_form(|buf| {
        buf.set_category(LogicType::ConceptAxiomDeduction);
        buf.set_related_concepts_csv("知识, 稳定, 环境");
        buf.set_premise("若 [[知识]] 在当前 [[环境]] 中具备 [[稳定]] 可复现性。");
        buf.update_step(0, "验证环境前提条件在重复实验下保持一致。".to_string());
        buf.update_step(1, "记录主体调用后输出的期望结果。".to_string());
        buf.set_conclusion("该规律可继续作为有效 [[知识]] 使用。");
    });
    ctrl.save_active_draft().expect("save new logic draft");

    let changes = ctrl.draft_changes();
    assert!(
        changes
            .iter()
            .any(|c| c.card_type == CardType::Logic && c.action == DraftAction::Added)
    );
    let diff = ctrl.active_diff().expect("active diff for added logic");
    assert!(diff.iter().any(|l| l.kind == DiffLineKind::Added));
    let (path, before, after) = ctrl.active_diff_texts().expect("diff texts");
    assert!(path.starts_with("logic/"));
    assert!(before.is_empty());
    assert!(after.contains("知识稳定性推导"));

    let existing_logic_id = ctrl.store.logic_cards()[0].id.clone();
    ctrl.select_logic(&existing_logic_id);
    ctrl.update_logic_form(|buf| {
        buf.set_conclusion("修改后的推理结论，用于验证单卡与全量撤销。");
    });
    ctrl.save_active_draft().expect("save modified logic draft");
    let mod_diff = ctrl.active_diff().expect("modified logic diff");
    assert!(mod_diff.iter().any(|l| l.kind == DiffLineKind::Added));
    assert!(mod_diff.iter().any(|l| l.kind == DiffLineKind::Removed));

    ctrl.revert_card(CardType::Logic, &existing_logic_id)
        .expect("revert single logic draft");
    assert!(
        !ctrl
            .draft_changes()
            .iter()
            .any(|c| c.card_id == existing_logic_id)
    );

    ctrl.revert_all().expect("revert all remaining drafts");
    assert!(ctrl.draft_changes().is_empty());
}

// ============================================================================
// F12: Desktop Auto-PR Modal & Export Panel (T1-F12-01..05)
// ============================================================================

#[test]
fn t1_f12_01_github_device_flow_generates_8char_code_and_polls_until_authorized() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, _state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "");

    let rt = shared_tokio_runtime().expect("shared tokio runtime");
    let device_info = rt
        .block_on(ctrl.start_github_device_flow())
        .expect("start device flow");
    let alnum_len = device_info
        .user_code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .count();
    assert_eq!(alnum_len, 8, "expected 8-char user code, got {}", device_info.user_code);
    assert!(ctrl.github_device_code.is_some());

    let poll = rt
        .block_on(ctrl.poll_github_device_flow())
        .expect("poll device flow");
    match poll {
        DeviceTokenPoll::Authorized {
            access_token,
            username,
        } => {
            assert_eq!(access_token, "gho_mock_token_123");
            assert_eq!(username, "mock-contributor");
        }
        other => panic!("expected Authorized, got {other:?}"),
    }
    assert_eq!(ctrl.store.repo_config().token, "gho_mock_token_123");
    assert_eq!(ctrl.store.repo_config().username, "mock-contributor");
    assert!(ctrl.github_device_code.is_none());
}

#[test]
fn t1_f12_02_gitee_pat_oauth_configures_target_with_chinese_guidance() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, _state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_gitee(&mut ctrl, &server.base_url(), "");

    assert_eq!(ctrl.gitee_notice(), GITEE_NO_DEVICE_FLOW_NOTICE);
    assert!(ctrl.gitee_notice().contains("Gitee"));

    let url = ctrl
        .gitee_authorize_url("http://127.0.0.1:43210/callback", "state_abc")
        .expect("gitee authorize url");
    assert!(url.starts_with(&server.base_url()));
    assert!(url.contains("/oauth/authorize"));
    assert!(url.contains("state=state_abc"));

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let identity = rt
        .block_on(ctrl.exchange_gitee_code("code_xyz", "http://127.0.0.1:43210/callback"))
        .expect("exchange gitee code");
    assert_eq!(identity.access_token, "gitee_oauth_token_789");
    assert_eq!(ctrl.store.repo_config().token, "gitee_oauth_token_789");
}

#[test]
fn t1_f12_03_submit_flow_records_progress_steps_and_persists_contribution_record() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_valid_token");

    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力并提交 PR 测试的生物主体。");
    });
    ctrl.save_active_draft().expect("save draft");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let record = rt
        .block_on(ctrl.submit_contribution_pr())
        .expect("submit contribution PR");
    assert_eq!(record.pr_number, Some(42));
    assert_eq!(record.status, ContributionStatus::Submitted);
    assert!(!ctrl.submit_steps.is_empty());
    assert!(ctrl.submit_steps.iter().all(|s| s.status == StepStatus::Done));
    assert_eq!(ctrl.store.contributions().len(), 1);
    assert!(ctrl.draft_changes().is_empty());

    let st = state.lock().expect("lock scenario");
    assert_eq!(st.created_branches.len(), 1);
    assert_eq!(st.committed_files.len(), 1);
    assert_eq!(st.created_prs.len(), 1);
    let pr_body = st.created_prs[0]["body"].as_str().unwrap_or("");
    assert!(pr_body.contains("DAG") || pr_body.contains("无环"));
}

#[test]
fn t1_f12_04_contribution_history_refreshes_pr_status_from_mock_api() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");

    let (server, state) = start_stateful_mock_server(MockGitScenario::default());
    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    configure_mock_github(&mut ctrl, &server.base_url(), "gho_valid_token");

    ctrl.select_concept("person");
    ctrl.update_concept_form(|buf| {
        buf.set_definition("具备 [[感知]]、[[记忆]] 与 [[行动]] 能力的生物主体（PR 状态刷新测试）。");
    });
    ctrl.save_active_draft().expect("save draft");

    let rt = shared_tokio_runtime().expect("tokio runtime");
    let rec = rt.block_on(ctrl.submit_contribution_pr()).expect("submit PR");
    assert_eq!(rec.status, ContributionStatus::Submitted);

    {
        let mut st = state.lock().expect("lock scenario");
        st.pr_state = "closed".to_string();
        st.pr_merged = true;
    }

    let refreshed = rt
        .block_on(ctrl.refresh_pr_statuses())
        .expect("refresh PR statuses");
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].status, ContributionStatus::Merged);
    assert_eq!(ctrl.store.contributions()[0].status, ContributionStatus::Merged);
    drop(ctrl);

    let reopened = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("reopen");
    assert_eq!(
        reopened.store.contributions()[0].status,
        ContributionStatus::Merged
    );
}

#[test]
fn t1_f12_05_in_app_export_panel_writes_4_jsonl_files_and_export_stats() {
    let ws = TempWorkspace::from_seed();
    let cfg_dir = TempWorkspace::blank_root();
    let cfg_path = cfg_dir.root().join("cfg.json");
    let out_dir = TempWorkspace::blank_root();

    let mut ctrl = DesktopAppController::open(Some(ws.root()), Some(&cfg_path)).expect("open");
    let stats = ctrl
        .export_jsonl_to_dir(out_dir.root())
        .expect("export JSONL bundle");
    assert_eq!(stats.total_concepts, 8);
    assert_eq!(stats.total_logic_cards, 3);
    assert!(stats.max_depth >= 3);
    assert!(stats.merged_samples >= 28);
    assert!(ctrl.last_export_bundle.is_some());

    for file in [
        "concepts_qa.jsonl",
        "recursive_dialogues.jsonl",
        "logic_reasoning.jsonl",
        "dataset_merged.jsonl",
    ] {
        let p = out_dir.root().join(file);
        assert!(p.is_file(), "missing export file {}", p.display());
        let raw = fs::read_to_string(&p).expect("read jsonl");
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(!lines.is_empty(), "{file} should not be empty");
        for line in lines {
            let val: Value = serde_json::from_str(line).expect("parse jsonl line");
            assert!(val["messages"].is_array(), "missing messages array in {file}");
        }
    }

    let stats_json: Value = serde_json::from_str(
        &fs::read_to_string(out_dir.root().join("export_stats.json")).expect("read export_stats.json"),
    )
    .expect("parse export_stats.json");
    assert_eq!(stats_json["mergedSamples"].as_u64(), Some(stats.merged_samples as u64));
}
