use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use worldtree_core::dag::{build_dag_report, get_subtree_node_ids};
use worldtree_core::diff::compute_line_diff;
use worldtree_core::exporter::build_export_datasets;
use worldtree_core::git_api::{GitClientOptions, GitHostClient};
use worldtree_core::models::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, DraftAction, DraftChange, ExampleKind,
    GitPlatform, LogicCard, RepoConfig, ValidationSeverity,
};
use worldtree_core::parser::{
    extract_bracket_links, parse_concept_markdown, parse_logic_markdown, slugify_term,
};
use worldtree_core::seed::load_embedded_seed_corpus;
use worldtree_core::storage::WorkspaceStore;
use worldtree_core::validator::validate_corpus;
use worldtree_e2e::{fixtures_dir, repo_root, run_worldtree_cli, start_stateful_mock_server, MockGitScenario, TempWorkspace};

fn contains_chinese(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

fn load_concepts_from_dir(dir: &Path) -> Vec<ConceptCard> {
    let mut out = Vec::new();
    let concepts_dir = dir.join("concepts");
    if concepts_dir.exists() {
        for entry in fs::read_dir(&concepts_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                let raw = fs::read_to_string(&path).unwrap();
                let stem = path.file_stem().and_then(|s| s.to_str());
                out.push(parse_concept_markdown(&raw, stem).unwrap());
            }
        }
    }
    out
}

fn load_logic_from_dir(dir: &Path) -> Vec<LogicCard> {
    let mut out = Vec::new();
    let logic_dir = dir.join("logic");
    if logic_dir.exists() {
        for entry in fs::read_dir(&logic_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("md") {
                let raw = fs::read_to_string(&path).unwrap();
                let stem = path.file_stem().and_then(|s| s.to_str());
                out.push(parse_logic_markdown(&raw, stem).unwrap());
            }
        }
    }
    out
}

fn valid_concept(id: &str, title: &str, def: &str) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: def.to_string(),
        anchor_criterion: String::new(),
        examples: vec![
            BoundaryExample {
                id: format!("{id}_neg"),
                kind: ExampleKind::Negative,
                content: "反例说明".to_string(),
                reason: "边界外".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "正例说明".to_string(),
                reason: "边界内".to_string(),
            },
        ],
        dialogues: vec![],
        raw_markdown: None,
    }
}

// ============================================================================
// F1 Boundary Cases (T2-F1-01..05)
// ============================================================================

#[test]
fn t2_f1_01_empty_uninitialized_workspace_dir_handling() {
    let blank = TempWorkspace::blank_root();
    let store =
        WorkspaceStore::open(blank.root(), None).expect("empty dir should fall back gracefully");
    assert_eq!(store.concepts().len(), 8);
}

#[test]
fn t2_f1_02_rustc_msrv_1100_enforced_in_manifest() {
    let root_toml = fs::read_to_string(repo_root().join("Cargo.toml")).unwrap();
    assert!(root_toml.contains("rust-version = \"1.100\""));
    assert!(root_toml.contains("edition = \"2024\""));
}

#[test]
fn t2_f1_03_missing_root_path_cli_returns_nonzero_cleanly() {
    let missing = std::env::temp_dir().join("worldtree_definitely_missing_dir_xyz_999");
    let out = run_worldtree_cli(&["validate", "--root", missing.to_str().unwrap()]);
    assert!(!out.success);
}

#[test]
fn t2_f1_04_cargo_lock_present_for_deterministic_builds() {
    assert!(
        repo_root().join("Cargo.lock").exists(),
        "root Cargo.lock should exist for reproducible Rust builds"
    );
}

#[test]
fn t2_f1_05_git_remote_or_commit_history_non_empty() {
    let out = Command::new("git")
        .args(["log", "-n", "1", "--oneline"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stdout).trim().is_empty());
}

// ============================================================================
// F2 Boundary Cases (T2-F2-01..05)
// ============================================================================

#[test]
fn t2_f2_01_malformed_and_missing_yaml_frontmatter() {
    let bad_yaml = fs::read_to_string(fixtures_dir().join("malformed/concepts/bad_yaml.md")).unwrap();
    let bad_err = parse_concept_markdown(&bad_yaml, Some("bad_yaml"))
        .expect_err("malformed/unclosed YAML frontmatter must return Parse error");
    assert!(
        matches!(bad_err, worldtree_core::WorldTreeError::Parse(_)),
        "expected Parse error for unclosed YAML, got: {bad_err}"
    );

    let closed_bad_yaml = "---\nid: bad\ntitle: [unclosed\n---\n\n## 直白定义\n损坏的YAML内容。\n";
    let closed_err = parse_concept_markdown(closed_bad_yaml, Some("closed_bad"))
        .expect_err("invalid YAML mapping in frontmatter must return Parse error");
    assert!(
        matches!(closed_err, worldtree_core::WorldTreeError::Parse(_)),
        "expected Parse error for invalid YAML mapping, got: {closed_err}"
    );

    let no_fm = fs::read_to_string(fixtures_dir().join("malformed/concepts/missing_frontmatter.md")).unwrap();
    let parsed_no_fm = parse_concept_markdown(&no_fm, Some("missing_frontmatter"))
        .expect("missing frontmatter should fall back to filename ID");
    assert_eq!(parsed_no_fm.id, "missing_frontmatter");
    assert_eq!(parsed_no_fm.status, ConceptStatus::Active);
}

#[test]
fn t2_f2_02_empty_body_and_missing_sections() {
    let md = "---\nid: minimal\ntitle: 极简概念\nstatus: active\n---\n";
    let parsed = parse_concept_markdown(md, Some("minimal")).expect("minimal frontmatter parses");
    assert!(parsed.definition.trim().is_empty());
    assert!(parsed.examples.is_empty());
    assert!(parsed.dialogues.is_empty());
}

#[test]
fn t2_f2_03_broken_brackets_and_pipe_aliases() {
    let broken_md = fs::read_to_string(fixtures_dir().join("malformed/concepts/broken_brackets.md")).unwrap();
    let parsed = parse_concept_markdown(&broken_md, Some("broken_brackets")).unwrap();
    let links = extract_bracket_links(&parsed.definition);
    assert!(links.contains(&"有效词条".to_string()));
    assert!(!links.iter().any(|l| l.contains("未闭合词条")));
}

#[test]
fn t2_f2_04_slugify_term_deterministic_for_cjk_punctuation_mixed_case() {
    let a = slugify_term("Knowledge / 知识 (V2)!");
    let b = slugify_term("Knowledge / 知识 (V2)!");
    assert_eq!(a, b);
    assert!(!a.is_empty());
    assert!(!a.contains('/'));
    assert!(!a.contains(' '));
}

#[test]
fn t2_f2_05_crlf_and_trailing_whitespace_normalization() {
    let crlf_md = "---\r\nid: crlf_card\r\ntitle: 换行测试  \r\nstatus: active\r\n---\r\n\r\n## 直白定义\r\n测试 [[变化]] 的换行。\r\n\r\n## 边界与反例\r\n- [反例] 无变化 | 原因：未动\r\n- [正例] 有变化 | 原因：读数差非零\r\n";
    let parsed = parse_concept_markdown(crlf_md, Some("crlf_card")).unwrap();
    assert_eq!(parsed.id, "crlf_card");
    assert_eq!(parsed.title.trim(), "换行测试");
    assert!(parsed.definition.contains("[[变化]]"));
    assert_eq!(parsed.examples.len(), 2);
}

// ============================================================================
// F3 Boundary Cases (T2-F3-01..05)
// ============================================================================

#[test]
fn t2_f3_01_direct_self_loop_detected() {
    let concepts = load_concepts_from_dir(&fixtures_dir().join("cycle_self"));
    let dag = build_dag_report(&concepts, &[]);
    assert!(!dag.cycles.is_empty(), "self loop must be detected");
    assert!(dag.cyclic_node_ids.contains("self_ref"));
}

#[test]
fn t2_f3_02_three_node_cycle_returns_complete_ordered_path() {
    let concepts = load_concepts_from_dir(&fixtures_dir().join("cycle_abc"));
    let dag = build_dag_report(&concepts, &[]);
    assert!(!dag.cycles.is_empty());
    let cyc = &dag.cycles[0];
    assert!(cyc.node_ids.len() >= 3);
    assert!(cyc.node_ids.contains(&"alpha".to_string()));
    assert!(cyc.node_ids.contains(&"beta".to_string()));
    assert!(cyc.node_ids.contains(&"gamma".to_string()));
    assert!(
        cyc.path_display.contains("概念甲")
            && cyc.path_display.contains("概念乙")
            && cyc.path_display.contains("概念丙")
    );
}

#[test]
fn t2_f3_03_disconnected_cyclic_and_acyclic_components() {
    let mut concepts = load_concepts_from_dir(&fixtures_dir().join("cycle_abc"));
    concepts.push(ConceptCard {
        id: "clean_anchor".to_string(),
        title: "干净锚点".to_string(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "独立可观测词条。".to_string(),
        anchor_criterion: "直接测量".to_string(),
        examples: vec![],
        dialogues: vec![],
        raw_markdown: None,
    });
    let dag = build_dag_report(&concepts, &[]);
    assert!(!dag.cycles.is_empty());
    assert!(!dag.cyclic_node_ids.contains("clean_anchor"));
    assert_eq!(dag.nodes["clean_anchor"].depth, 0);
}

#[test]
fn t2_f3_04_diamond_dag_computes_l2_without_false_cycle() {
    let a = ConceptCard {
        id: "a".to_string(),
        title: "底层A".to_string(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "底层锚点。".to_string(),
        anchor_criterion: "测A".to_string(),
        examples: vec![],
        dialogues: vec![],
        raw_markdown: None,
    };
    let b = valid_concept("b", "中层B", "依赖 [[底层A]]。");
    let c = valid_concept("c", "中层C", "依赖 [[底层A]]。");
    let d = valid_concept("d", "顶层D", "同时依赖 [[中层B]] 与 [[中层C]]。");

    let dag = build_dag_report(&[a, b, c, d], &[]);
    assert!(dag.cycles.is_empty(), "diamond DAG must NOT be flagged as cycle");
    assert_eq!(dag.nodes["a"].depth, 0);
    assert_eq!(dag.nodes["b"].depth, 1);
    assert_eq!(dag.nodes["c"].depth, 1);
    assert_eq!(dag.nodes["d"].depth, 2);
}

#[test]
fn t2_f3_05_nonexistent_focus_and_zero_hops_subtree() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let empty_sub = get_subtree_node_ids(&dag, "nonexistent_node_999", 2);
    assert!(empty_sub.is_empty());

    let zero_hop = get_subtree_node_ids(&dag, "knowledge", 0);
    assert!(zero_hop.contains("knowledge"));
    assert_eq!(zero_hop.len(), 1);
}

// ============================================================================
// F4 Boundary Cases (T2-F4-01..05)
// ============================================================================

#[test]
fn t2_f4_01_duplicate_concept_and_logic_ids_rejected() {
    let c1 = valid_concept("dup_id", "词条一", "定义一。");
    let c2 = valid_concept("dup_id", "词条二", "定义二。");
    let logic = load_logic_from_dir(&fixtures_dir().join("invalid_logic"));
    let concepts = vec![c1, c2];
    let dag = build_dag_report(&concepts, &logic);
    let report = validate_corpus(&concepts, &logic, &dag);
    assert!(!report.can_submit);
    assert!(report.issues.iter().any(|i| i.code.contains("DUPLICATE")));
}

#[test]
fn t2_f4_02_anchor_missing_criterion_error_and_anchor_with_deps_warning() {
    let bad_anchors = load_concepts_from_dir(&fixtures_dir().join("invalid_anchor"));
    let dag = build_dag_report(&bad_anchors, &[]);
    let rep = validate_corpus(&bad_anchors, &[], &dag);
    assert!(!rep.can_submit);
    assert!(rep
        .issues
        .iter()
        .any(|i| i.severity == ValidationSeverity::Error && i.code.contains("ANCHOR")));

    let anchor_with_dep = ConceptCard {
        id: "anc_dep".to_string(),
        title: "带依赖锚点".to_string(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "引用了 [[其他词]]。".to_string(),
        anchor_criterion: "直接读数".to_string(),
        examples: vec![BoundaryExample {
            id: "ex".to_string(),
            kind: ExampleKind::Negative,
            content: "反例".to_string(),
            reason: "原因".to_string(),
        }],
        dialogues: vec![],
        raw_markdown: None,
    };
    let dag2 = build_dag_report(&[anchor_with_dep.clone()], &[]);
    let rep2 = validate_corpus(&[anchor_with_dep], &[], &dag2);
    assert!(rep2
        .issues
        .iter()
        .any(|i| i.severity == ValidationSeverity::Warning && i.code.contains("ANCHOR")));
}

#[test]
fn t2_f4_03_missing_all_boundaries_error_vs_missing_counterexample_warning() {
    let no_bound = load_concepts_from_dir(&fixtures_dir().join("invalid_boundary"));
    let dag = build_dag_report(&no_bound, &[]);
    let rep = validate_corpus(&no_bound, &[], &dag);
    assert!(!rep.can_submit);
    assert!(rep
        .issues
        .iter()
        .any(|i| i.severity == ValidationSeverity::Error && i.code.contains("BOUNDARY")));

    let mut pos_only = valid_concept("pos_only", "仅正例", "定义。");
    pos_only.examples.retain(|e| e.kind == ExampleKind::Positive);
    let dag2 = build_dag_report(&[pos_only.clone()], &[]);
    let rep2 = validate_corpus(&[pos_only], &[], &dag2);
    assert!(rep2.can_submit);
    assert!(rep2.issues.iter().any(|i| i.severity == ValidationSeverity::Warning));
}

#[test]
fn t2_f4_04_metaphor_and_buzzword_redlines_detected() {
    let style_dir = fixtures_dir().join("invalid_style");
    let concepts = load_concepts_from_dir(&style_dir);
    let logic = load_logic_from_dir(&style_dir);
    let dag = build_dag_report(&concepts, &logic);
    let rep = validate_corpus(&concepts, &logic, &dag);
    assert!(
        rep.issues.iter().any(|i| i.code.contains("STYLE") || i.message.contains("比喻") || i.message.contains("黑话")),
        "expected style redline diagnostics, got: {:?}",
        rep.issues
    );
}

#[test]
fn t2_f4_05_logic_empty_premise_few_steps_empty_conclusion() {
    let logic = load_logic_from_dir(&fixtures_dir().join("invalid_logic"));
    let dag = build_dag_report(&[], &logic);
    let rep = validate_corpus(&[], &logic, &dag);
    assert!(!rep.can_submit);
    assert!(rep.error_count >= 4);
}

// ============================================================================
// F5 Boundary Cases (T2-F5-01..05)
// ============================================================================

#[test]
fn t2_f5_01_corrupting_seed_copy_with_cycle_fails_validation() {
    let ws = TempWorkspace::from_seed_with_fixture("cycle_abc");
    let concepts = load_concepts_from_dir(ws.root());
    let logic = load_logic_from_dir(ws.root());
    let dag = build_dag_report(&concepts, &logic);
    let rep = validate_corpus(&concepts, &logic, &dag);
    assert!(!rep.can_submit);
    assert!(!dag.cycles.is_empty());
}

#[test]
fn t2_f5_02_stripping_anchor_criterion_from_change_fails_validation() {
    let ws = TempWorkspace::from_seed();
    let mut concepts = load_concepts_from_dir(ws.root());
    let logic = load_logic_from_dir(ws.root());
    let change = concepts.iter_mut().find(|c| c.id == "change").unwrap();
    change.anchor_criterion.clear();
    let dag = build_dag_report(&concepts, &logic);
    let rep = validate_corpus(&concepts, &logic, &dag);
    assert!(!rep.can_submit);
}

#[test]
fn t2_f5_03_adding_duplicate_seed_card_fails_validation() {
    let (mut concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dup = concepts[0].clone();
    concepts.push(dup);
    let dag = build_dag_report(&concepts, &logic);
    let rep = validate_corpus(&concepts, &logic, &dag);
    assert!(!rep.can_submit);
}

#[test]
fn t2_f5_04_missing_seed_dir_handled_cleanly_by_cli() {
    let missing = std::env::temp_dir().join("worldtree_missing_seed_dir_check");
    let out = run_worldtree_cli(&["stats", "--root", missing.to_str().unwrap()]);
    assert!(!out.success);
}

#[test]
fn t2_f5_05_seed_corpus_zero_cycle_invariant() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let rep = validate_corpus(&concepts, &logic, &dag);
    assert!(dag.cycles.is_empty());
    assert_eq!(rep.error_count, 0);
    assert!(rep.can_submit);
}

// ============================================================================
// F6 Boundary Cases (T2-F6-01..05)
// ============================================================================

#[test]
fn t2_f6_01_corrupted_state_json_recovers_without_panic() {
    let ws = TempWorkspace::from_seed();
    let state_dir = ws.root().join(".worldtree");
    fs::create_dir_all(&state_dir).unwrap();
    fs::write(state_dir.join("state.json"), "{broken json!!!").unwrap();

    // Corrupted state.json returns a structured Err without panicking or losing disk corpus
    let res = WorkspaceStore::open(ws.root(), None);
    assert!(res.is_err(), "corrupted state.json must return structured Err without panicking");

    // Reopening with a fresh state path recovers all 8 seed concepts from disk
    let recovered = WorkspaceStore::open(ws.root(), Some(state_dir.join("recovered.json")))
        .expect("fresh state file should load disk corpus cleanly");
    assert_eq!(recovered.concepts().len(), 8);
}

#[test]
fn t2_f6_02_nonexistent_workspace_dir_handled_without_panic() {
    let ws = TempWorkspace::blank_root();
    let file_path = ws.root().join("not_a_directory.txt");
    fs::write(&file_path, "plain file").unwrap();
    let res = WorkspaceStore::open(&file_path, None);
    assert!(res.is_err(), "passing a regular file as workspace root must return Err without panic");
}

#[test]
fn t2_f6_03_diff_of_identical_strings_has_zero_changes() {
    let diff = compute_line_diff("a\nb\nc", "a\nb\nc");
    assert!(!diff.is_empty());
    assert!(diff
        .iter()
        .all(|l| l.kind == worldtree_core::models::DiffLineKind::Same));
}

#[test]
fn t2_f6_04_diff_empty_to_multiline_and_multiline_to_empty() {
    let add = compute_line_diff("", "line1\nline2");
    assert_eq!(
        add.iter()
            .filter(|l| l.kind == worldtree_core::models::DiffLineKind::Added)
            .count(),
        2
    );

    let rem = compute_line_diff("line1\nline2", "");
    assert_eq!(
        rem.iter()
            .filter(|l| l.kind == worldtree_core::models::DiffLineKind::Removed)
            .count(),
        2
    );
}

#[test]
fn t2_f6_05_reverting_absent_draft_is_safe_noop() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    store
        .revert_concept_draft("not_modified_id")
        .expect("reverting non-draft concept should be safe no-op");
    store
        .revert_logic_draft("not_modified_logic")
        .expect("reverting non-draft logic should be safe no-op");
    assert!(store.compute_draft_changes().is_empty());
}

// ============================================================================
// F7 Boundary Cases (T2-F7-01..05)
// ============================================================================

#[tokio::test]
async fn t2_f7_01_github_device_flow_error_states_produce_chinese_errors() {
    for err_code in ["expired_token", "access_denied"] {
        let mut scenario = MockGitScenario::default();
        scenario.device_token_sequence = vec![json!({"error": err_code})];
        let (server, _) = start_stateful_mock_server(scenario);
        let cfg = RepoConfig {
            platform: GitPlatform::GitHub,
            owner: "o".into(),
            repo: "r".into(),
            base_branch: "main".into(),
            oauth_client_id: "cid".into(),
            api_base_url: Some(server.base_url()),
            oauth_base_url: Some(server.base_url()),
            ..Default::default()
        };
        let client = GitHostClient::new().unwrap();
        let err = client
            .poll_github_device_token(&cfg, "dev_code_999")
            .await
            .expect_err("device flow error should fail");
        let msg = err.to_string();
        assert!(contains_chinese(&msg), "expected Chinese error for {err_code}, got: {msg}");
    }
}

#[tokio::test]
async fn t2_f7_02_github_async_fork_poll_exhaustion_fails_cleanly() {
    let mut scenario = MockGitScenario::default();
    scenario.fork_status = 202;
    scenario.fork_poll_404_count = 1000;
    let (server, _) = start_stateful_mock_server(scenario);
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        token: "tok".into(),
        username: "mock-contributor".into(),
        api_base_url: Some(server.base_url()),
        oauth_base_url: Some(server.base_url()),
        ..Default::default()
    };
    let client = GitHostClient::with_options(GitClientOptions {
        fork_poll_attempts: 3,
        fork_poll_interval: Duration::from_millis(10),
        request_timeout: Duration::from_secs(5),
    })
    .unwrap();
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let val = validate_corpus(&concepts, &logic, &dag);
    let changes = vec![DraftChange {
        path: "concepts/x.md".into(),
        card_type: CardType::Concept,
        card_id: "x".into(),
        title: "x".into(),
        action: DraftAction::Added,
        before_content: String::new(),
        after_content: "x".into(),
    }];
    let err = client
        .submit_contribution_pr(&cfg, &cfg.token, &changes, &dag, &val, |_| {})
        .await
        .expect_err("fork timeout should fail cleanly");
    assert!(contains_chinese(&err.to_string()));
}

#[tokio::test]
async fn t2_f7_03_gitee_409_conflict_handled_in_chinese() {
    let mut scenario = MockGitScenario::default();
    scenario.gitee_contents_conflict_status = Some(409);
    let (server, _) = start_stateful_mock_server(scenario);
    let cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "simple-calcate".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        token: "tok".into(),
        username: "mock-contributor".into(),
        api_base_url: Some(format!("{}/api/v5", server.base_url())),
        oauth_base_url: Some(server.base_url()),
        ..Default::default()
    };
    let client = GitHostClient::new().unwrap();
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let val = validate_corpus(&concepts, &logic, &dag);
    let changes = vec![DraftChange {
        path: "concepts/x.md".into(),
        card_type: CardType::Concept,
        card_id: "x".into(),
        title: "x".into(),
        action: DraftAction::Added,
        before_content: String::new(),
        after_content: "x".into(),
    }];
    let err = client
        .submit_contribution_pr(&cfg, &cfg.token, &changes, &dag, &val, |_| {})
        .await
        .expect_err("409 conflict should fail with Chinese explanation");
    assert!(contains_chinese(&err.to_string()));
}

#[tokio::test]
async fn t2_f7_04_invalid_token_401_and_403_return_chinese_error() {
    for status in [401u16, 403u16] {
        let mut scenario = MockGitScenario::default();
        scenario.auth_error_status = Some(status);
        let (server, _) = start_stateful_mock_server(scenario);
        let cfg = RepoConfig {
            platform: GitPlatform::GitHub,
            owner: "o".into(),
            repo: "r".into(),
            base_branch: "main".into(),
            token: "bad".into(),
            api_base_url: Some(server.base_url()),
            oauth_base_url: Some(server.base_url()),
            ..Default::default()
        };
        let client = GitHostClient::new().unwrap();
        let (concepts, logic) = load_embedded_seed_corpus().unwrap();
        let dag = build_dag_report(&concepts, &logic);
        let val = validate_corpus(&concepts, &logic, &dag);
        let changes = vec![DraftChange {
            path: "concepts/x.md".into(),
            card_type: CardType::Concept,
            card_id: "x".into(),
            title: "x".into(),
            action: DraftAction::Added,
            before_content: String::new(),
            after_content: "x".into(),
        }];
        let err = client
            .submit_contribution_pr(&cfg, "bad", &changes, &dag, &val, |_| {})
            .await
            .expect_err("401/403 must fail");
        let msg = err.to_string();
        assert!(contains_chinese(&msg), "expected Chinese error for {status}, got: {msg}");
    }
}

#[tokio::test]
async fn t2_f7_05_unreachable_host_returns_chinese_error_no_panic() {
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "o".into(),
        repo: "r".into(),
        base_branch: "main".into(),
        api_base_url: Some("http://127.0.0.1:1".to_string()),
        oauth_base_url: Some("http://127.0.0.1:1".to_string()),
        ..Default::default()
    };
    let client = GitHostClient::new().unwrap();
    let err = client
        .sync_upstream_corpus(&cfg)
        .await
        .expect_err("unreachable endpoint should return Err");
    assert!(contains_chinese(&err.to_string()));
}

// ============================================================================
// F8 Boundary Cases (T2-F8-01..05)
// ============================================================================

#[test]
fn t2_f8_01_cli_validate_fails_on_cycle_and_prints_path() {
    let ws = TempWorkspace::from_fixture("cycle_abc");
    let out = run_worldtree_cli(&["validate", "--root", ws.root().to_str().unwrap()]);
    assert!(!out.success, "cyclic corpus must exit non-zero");
    let combined = format!("{}{}", out.stdout, out.stderr);
    assert!(
        combined.contains("概念甲") && combined.contains("概念乙") && combined.contains("概念丙"),
        "expected full cycle path in CLI output:\n{combined}"
    );
}

#[test]
fn t2_f8_02_cli_export_reports_or_rejects_blocking_errors() {
    let ws = TempWorkspace::from_fixture("cycle_abc");
    let out_dir = TempWorkspace::blank_root();
    let out = run_worldtree_cli(&[
        "export",
        "--root",
        ws.root().to_str().unwrap(),
        "--out",
        out_dir.root().to_str().unwrap(),
    ]);
    assert!(
        !out.success,
        "exporting cyclic/blocking corpus should exit non-zero"
    );
}

#[test]
fn t2_f8_03_empty_corpus_export_yields_zero_samples() {
    let dag = build_dag_report(&[], &[]);
    let val = validate_corpus(&[], &[], &dag);
    let bundle = build_export_datasets(&[], &[], &dag, &val);
    assert_eq!(bundle.stats.qa_samples, 0);
    assert_eq!(bundle.stats.dialogue_samples, 0);
    assert_eq!(bundle.stats.logic_samples, 0);
    assert_eq!(bundle.stats.merged_samples, 0);
}

#[test]
fn t2_f8_04_cli_nonexistent_root_exits_nonzero() {
    let missing = std::env::temp_dir().join("worldtree_cli_missing_root_12345");
    let out = run_worldtree_cli(&["validate", "--root", missing.to_str().unwrap()]);
    assert!(!out.success);
}

#[test]
fn t2_f8_05_cli_export_creates_nested_out_directory() {
    let ws = TempWorkspace::from_seed();
    let out_parent = TempWorkspace::blank_root();
    let nested_out = out_parent.root().join("nested").join("export_out");
    let out = run_worldtree_cli(&[
        "export",
        "--root",
        ws.root().to_str().unwrap(),
        "--out",
        nested_out.to_str().unwrap(),
    ]);
    assert!(out.success, "export should create nested --out dir: {}", out.stderr);
    assert!(nested_out.join("dataset_merged.jsonl").exists());
}
