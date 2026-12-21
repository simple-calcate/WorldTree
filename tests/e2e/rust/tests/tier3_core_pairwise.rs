use std::fs;
use worldtree_core::dag::build_dag_report;
use worldtree_core::diff::compute_line_diff;
use worldtree_core::exporter::build_export_datasets;
use worldtree_core::git_api::GitHostClient;
use worldtree_core::models::{
    BoundaryExample, ConceptCard, ConceptStatus, DiffLineKind, ExampleKind, GitPlatform,
    RepoConfig,
};
use worldtree_core::parser::{parse_concept_markdown, parse_logic_markdown, serialize_concept_markdown};
use worldtree_core::storage::WorkspaceStore;
use worldtree_core::validator::validate_corpus;
use worldtree_e2e::{
    fixtures_dir, run_worldtree_cli, start_stateful_mock_server, MockGitScenario, TempWorkspace,
};

fn make_valid_concept(id: &str, title: &str, status: ConceptStatus, def: &str, criterion: &str) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status,
        aliases: vec![],
        definition: def.to_string(),
        anchor_criterion: criterion.to_string(),
        examples: vec![
            BoundaryExample {
                id: format!("{id}_neg"),
                kind: ExampleKind::Negative,
                content: "边界外样本".to_string(),
                reason: "缺少前置条件".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "边界内样本".to_string(),
                reason: "满足条件".to_string(),
            },
        ],
        dialogues: vec![],
        raw_markdown: None,
    }
}

#[test]
fn t3_01_f2_f3_add_bracket_dep_updates_depth_and_redlinks() {
    let base = make_valid_concept("base", "基元", ConceptStatus::Anchor, "基础可测对象。", "直接读取读数");
    let mut derived = make_valid_concept("drv", "派生词", ConceptStatus::Active, "最初依赖 [[基元]]。", "");
    let dag1 = build_dag_report(&[base.clone(), derived.clone()], &[]);
    assert_eq!(dag1.nodes["drv"].depth, 1);
    assert!(dag1.red_links.is_empty());

    derived.definition = "现在依赖 [[基元]] 与 [[新红链词]]。".to_string();
    let md = serialize_concept_markdown(&derived);
    let reparsed = parse_concept_markdown(&md, Some("drv")).unwrap();
    let dag2 = build_dag_report(&[base, reparsed], &[]);
    assert!(dag2.red_links.iter().any(|r| r.term == "新红链词"));
}

#[test]
fn t3_02_f3_f4_cycle_abc_triggers_chinese_circular_dependency() {
    let ws = TempWorkspace::from_fixture("cycle_abc");
    let mut concepts = Vec::new();
    for name in ["alpha.md", "beta.md", "gamma.md"] {
        let raw = fs::read_to_string(ws.root().join("concepts").join(name)).unwrap();
        concepts.push(parse_concept_markdown(&raw, Some(name.trim_end_matches(".md"))).unwrap());
    }
    let dag = build_dag_report(&concepts, &[]);
    let val = validate_corpus(&concepts, &[], &dag);
    assert!(!dag.cycles.is_empty());
    assert!(!val.can_submit);
    let cyc_issue = val
        .issues
        .iter()
        .find(|i| i.code == "CIRCULAR_DEPENDENCY")
        .expect("CIRCULAR_DEPENDENCY issue");
    assert!(cyc_issue.message.contains("概念甲"));
    assert!(cyc_issue.message.contains("概念乙"));
    assert!(cyc_issue.message.contains("概念丙"));
}

#[test]
fn t3_03_f3_f6_claim_redlink_draft_persists_and_updates_depth() {
    let ws = TempWorkspace::from_seed();
    {
        let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
        let dag_before = build_dag_report(store.concepts(), store.logic_cards());
        assert!(dag_before.red_links.iter().any(|r| r.term == "感知"));

        let claimed = make_valid_concept(
            "perception",
            "感知",
            ConceptStatus::Anchor,
            "感官接收外部物理刺激的过程。",
            "刺激产生神经电位差",
        );
        store.save_concept(None, claimed).unwrap();
    }

    let reloaded = WorkspaceStore::open(ws.root(), None).unwrap();
    let dag_after = build_dag_report(reloaded.concepts(), reloaded.logic_cards());
    assert!(
        !dag_after.red_links.iter().any(|r| r.term == "感知"),
        "claimed red-link 感知 should leave red-link pool"
    );
    assert!(dag_after.nodes["person"].dependencies.contains(&"perception".to_string()));
}

#[test]
fn t3_04_f4_f6_style_or_boundary_error_diff_and_revert() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();

    let mut card = store.concepts().iter().find(|c| c.id == "change").unwrap().clone();
    card.definition = "变化就像一条奔腾的河流。".to_string();
    card.examples.clear();
    store.save_concept(Some("change"), card).unwrap();

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    assert!(!val.can_submit);
    assert!(val.issues.iter().any(|i| i.code.contains("STYLE")));

    let draft = store
        .compute_draft_changes()
        .into_iter()
        .find(|d| d.card_id == "change")
        .unwrap();
    let diff = compute_line_diff(&draft.before_content, &draft.after_content);
    assert!(diff
        .iter()
        .any(|l| l.kind == DiffLineKind::Added && l.text.contains("就像一条奔腾的河流")));

    store.revert_concept_draft("change").unwrap();
    let dag_clean = build_dag_report(store.concepts(), store.logic_cards());
    let val_clean = validate_corpus(store.concepts(), store.logic_cards(), &dag_clean);
    assert!(val_clean.can_submit);
}

#[test]
fn t3_05_f4_f8_cli_validate_fails_on_invalid_card_then_succeeds_after_fix() {
    let ws = TempWorkspace::from_seed_with_fixture("invalid_anchor");
    let fail_out = run_worldtree_cli(&["validate", "--root", ws.root().to_str().unwrap()]);
    assert!(!fail_out.success);

    let fixed = serialize_concept_markdown(&make_valid_concept(
        "bad_anchor",
        "修复后锚点",
        ConceptStatus::Anchor,
        "已补全操作性判据的锚点。",
        "标准卡尺测量读数大于零",
    ));
    ws.write_concept("bad_anchor.md", &fixed);

    let pass_out = run_worldtree_cli(&["validate", "--root", ws.root().to_str().unwrap()]);
    assert!(pass_out.success, "expected pass after fix: {}", pass_out.stderr);
}

#[test]
fn t3_06_f2_f8_all_dialogue_and_logic_types_export_exact_files() {
    let ws = TempWorkspace::from_seed_with_fixture("valid_extra");
    let out_dir = TempWorkspace::blank_root();
    let exp = run_worldtree_cli(&[
        "export",
        "--root",
        ws.root().to_str().unwrap(),
        "--out",
        out_dir.root().to_str().unwrap(),
    ]);
    assert!(exp.success, "export failed: {}", exp.stderr);

    let dialogues = fs::read_to_string(out_dir.root().join("recursive_dialogues.jsonl")).unwrap();
    assert!(dialogues.contains("recursive_unpacking"));
    assert!(dialogues.contains("boundary_probe"));
    assert!(dialogues.contains("disambiguation"));
    assert!(dialogues.contains("de_labeling"));

    let logic_jsonl = fs::read_to_string(out_dir.root().join("logic_reasoning.jsonl")).unwrap();
    assert!(logic_jsonl.lines().count() >= 8);

    // Also verify build_export_datasets directly on parsed valid_extra
    let mut concepts = Vec::new();
    for entry in fs::read_dir(fixtures_dir().join("valid_extra/concepts")).unwrap() {
        let p = entry.unwrap().path();
        concepts.push(
            parse_concept_markdown(
                &fs::read_to_string(&p).unwrap(),
                p.file_stem().and_then(|s| s.to_str()),
            )
            .unwrap(),
        );
    }
    let mut logic = Vec::new();
    for entry in fs::read_dir(fixtures_dir().join("valid_extra/logic")).unwrap() {
        let p = entry.unwrap().path();
        logic.push(
            parse_logic_markdown(
                &fs::read_to_string(&p).unwrap(),
                p.file_stem().and_then(|s| s.to_str()),
            )
            .unwrap(),
        );
    }
    let dag = build_dag_report(&concepts, &logic);
    let val = validate_corpus(&concepts, &logic, &dag);
    let bundle = build_export_datasets(&concepts, &logic, &dag, &val);
    assert_eq!(bundle.stats.valid_logic_cards, 5);
}

#[tokio::test]
async fn t3_07_f6_f7_local_drafts_sync_and_submit_only_changed_files() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    let new_card = make_valid_concept("perception", "感知", ConceptStatus::Anchor, "感官接收信号。", "电压变化");
    store.save_concept(None, new_card).unwrap();
    let changes = store.compute_draft_changes();
    assert_eq!(changes.len(), 1);

    let mut scenario = MockGitScenario::default();
    scenario.upstream_files.insert(
        "concepts/change.md".into(),
        fs::read_to_string(ws.root().join("concepts/change.md")).unwrap(),
    );
    let (server, state) = start_stateful_mock_server(scenario);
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

    let client = GitHostClient::new().unwrap();
    let snap = client.sync_upstream_corpus(&cfg).await.unwrap();
    let _outcome = store.apply_synced_snapshot(snap, false).unwrap();
    assert_eq!(
        store.compute_draft_changes().len(),
        1,
        "local draft must be preserved across sync"
    );

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let _pr = client
        .submit_contribution_pr(&cfg, &cfg.token, &store.compute_draft_changes(), &dag, &val, |_| {})
        .await
        .unwrap();
    let st = state.lock().unwrap();
    assert_eq!(st.committed_files.len(), 1);
    assert_eq!(st.committed_files[0].1, "concepts/perception.md");
}

#[tokio::test]
async fn t3_08_f1_f7_f8_config_switch_github_gitee_consistent_export_and_pr() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    store
        .save_concept(
            None,
            make_valid_concept(
                "action",
                "行动",
                ConceptStatus::Anchor,
                "改变外部物理状态的动作。",
                "产生位移",
            ),
        )
        .unwrap();
    let changes = store.compute_draft_changes();
    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let bundle = build_export_datasets(store.concepts(), store.logic_cards(), &dag, &val);
    assert!(bundle.stats.merged_samples >= 28);

    let (gh_srv, _gh_state) = start_stateful_mock_server(MockGitScenario::default());
    let (gt_srv, _gt_state) = start_stateful_mock_server(MockGitScenario::default());

    let gh_cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        token: "tok".into(),
        username: "mock-contributor".into(),
        api_base_url: Some(gh_srv.base_url()),
        oauth_base_url: Some(gh_srv.base_url()),
        ..Default::default()
    };
    let gt_cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "simple-calcate".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        token: "tok".into(),
        username: "mock-contributor".into(),
        api_base_url: Some(format!("{}/api/v5", gt_srv.base_url())),
        oauth_base_url: Some(gt_srv.base_url()),
        ..Default::default()
    };

    let client = GitHostClient::new().unwrap();
    let gh_rec = client
        .submit_contribution_pr(&gh_cfg, &gh_cfg.token, &changes, &dag, &val, |_| {})
        .await
        .unwrap();
    let gt_rec = client
        .submit_contribution_pr(&gt_cfg, &gt_cfg.token, &changes, &dag, &val, |_| {})
        .await
        .unwrap();

    assert_eq!(gh_rec.platform, GitPlatform::GitHub);
    assert_eq!(gt_rec.platform, GitPlatform::Gitee);
    assert_eq!(gh_rec.changed_count, gt_rec.changed_count);
}
