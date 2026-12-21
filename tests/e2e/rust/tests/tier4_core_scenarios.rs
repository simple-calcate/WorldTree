use serde_json::{json, Value};
use std::fs;
use worldtree_core::dag::build_dag_report;
use worldtree_core::diff::compute_line_diff;
use worldtree_core::exporter::build_export_datasets;
use worldtree_core::git_api::{DeviceTokenPoll, GitHostClient};
use worldtree_core::models::{
    BoundaryExample, ConceptCard, ConceptStatus, ContributionStatus, DialogueBranch, DialogueRole,
    DialogueTurn, DialogueType, DiffLineKind, ExampleKind, GitPlatform, LogicCard, LogicType,
    RepoConfig,
};
use worldtree_core::parser::{
    parse_logic_markdown, serialize_concept_markdown, serialize_logic_markdown,
};
use worldtree_core::storage::WorkspaceStore;
use worldtree_core::validator::validate_corpus;
use worldtree_e2e::{run_worldtree_cli, start_stateful_mock_server, MockGitScenario, TempWorkspace};

fn make_concept(id: &str, title: &str, status: ConceptStatus, def: &str, criterion: &str) -> ConceptCard {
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
                content: "边界外对照情况".to_string(),
                reason: "不满足核心要素".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "边界内标准情况".to_string(),
                reason: "满足全部要素".to_string(),
            },
        ],
        dialogues: vec![],
        raw_markdown: None,
    }
}

#[test]
fn t4_s1_new_corpus_onboarding_and_cli_export() {
    let ws = TempWorkspace::from_seed();
    let c1 = make_concept(
        "signal",
        "信号",
        ConceptStatus::Anchor,
        "可被标准检测器读取的状态差异载体。",
        "两次采样读数出现可重复离散差异",
    );
    let c2 = make_concept(
        "control_loop",
        "控制闭环",
        ConceptStatus::Active,
        "结合 [[知识]] 与 [[信号]] 持续校正输出偏差的机制。",
        "",
    );
    ws.write_concept("signal.md", &serialize_concept_markdown(&c1));
    ws.write_concept("control_loop.md", &serialize_concept_markdown(&c2));

    let logic = LogicCard {
        id: "logic_s1_control".to_string(),
        title: "控制闭环失效的归因推导".to_string(),
        category: LogicType::ConceptAxiomDeduction,
        related_concepts: vec!["knowledge".into(), "signal".into(), "control_loop".into()],
        premise: "控制器中断了 [[信号]] 采集通道。".to_string(),
        steps: vec![
            "引用 [[控制闭环]] 定义，确认其依赖实时 [[信号]] 输入。".to_string(),
            "因输入中断，无法依据 [[知识]] 规则调节偏差。".to_string(),
        ],
        conclusion: "系统退出有效 [[控制闭环]] 状态。".to_string(),
        raw_markdown: None,
    };
    ws.write_logic("logic_s1_control.md", &serialize_logic_markdown(&logic));

    let val_out = run_worldtree_cli(&["validate", "--root", ws.root().to_str().unwrap()]);
    assert!(val_out.success, "S1 validate failed: {}", val_out.stderr);

    let stats_out = run_worldtree_cli(&["stats", "--root", ws.root().to_str().unwrap(), "--json"]);
    assert!(stats_out.success);
    let stats_json: Value = serde_json::from_str(&stats_out.stdout).unwrap();
    let max_depth = stats_json["maxDepth"]
        .as_u64()
        .or_else(|| stats_json["max_depth"].as_u64())
        .unwrap_or(0);
    assert!(max_depth >= 4, "expected depth >= L4 after adding control_loop over knowledge");

    let out_dir = TempWorkspace::blank_root();
    let exp_out = run_worldtree_cli(&[
        "export",
        "--root",
        ws.root().to_str().unwrap(),
        "--out",
        out_dir.root().to_str().unwrap(),
    ]);
    assert!(exp_out.success);
    assert!(out_dir.root().join("concepts_qa.jsonl").exists());
    assert!(out_dir.root().join("recursive_dialogues.jsonl").exists());
    assert!(out_dir.root().join("logic_reasoning.jsonl").exists());
    assert!(out_dir.root().join("dataset_merged.jsonl").exists());
    assert!(out_dir.root().join("export_stats.json").exists());
}

#[test]
fn t4_s2_cycle_injection_diagnosis_fix_and_draft_persistence() {
    let ws = TempWorkspace::from_seed();
    {
        let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
        // Inject 3-node cycle: change -> experience -> knowledge -> change
        // (knowledge -> experience -> change already exists in seed; make change -> [[知识]])
        let mut change = store.concepts().iter().find(|c| c.id == "change").unwrap().clone();
        change.definition = "依赖 [[知识]] 才能定义的变化（故意注入闭环）。".to_string();
        store.save_concept(Some("change"), change).unwrap();

        let mut note_card = store.concepts().iter().find(|c| c.id == "boundary").unwrap().clone();
        note_card.definition = "用于判定内部或外部的清晰界线（保留非闭环编辑）。".to_string();
        store.save_concept(Some("boundary"), note_card).unwrap();
    }

    // Restart store & verify drafts persist + cycle detected
    let mut restarted = WorkspaceStore::open(ws.root(), None).unwrap();
    let dag = build_dag_report(restarted.concepts(), restarted.logic_cards());
    let val = validate_corpus(restarted.concepts(), restarted.logic_cards(), &dag);
    assert!(!dag.cycles.is_empty());
    assert!(!val.can_submit);

    let change_draft = restarted
        .compute_draft_changes()
        .into_iter()
        .find(|d| d.card_id == "change")
        .unwrap();
    let diff = compute_line_diff(&change_draft.before_content, &change_draft.after_content);
    assert!(diff.iter().any(|l| l.kind == DiffLineKind::Added && l.text.contains("[[知识]]")));

    // Fix cyclic link while preserving non-cyclic boundary edit
    let mut fixed_change = restarted
        .concepts()
        .iter()
        .find(|c| c.id == "change")
        .unwrap()
        .clone();
    fixed_change.definition = "同一观测对象在两个时间点下的可测量属性差异。".to_string();
    restarted.save_concept(Some("change"), fixed_change).unwrap();

    let dag_ok = build_dag_report(restarted.concepts(), restarted.logic_cards());
    let val_ok = validate_corpus(restarted.concepts(), restarted.logic_cards(), &dag_ok);
    assert!(dag_ok.cycles.is_empty());
    assert!(val_ok.can_submit);
    assert!(restarted
        .compute_draft_changes()
        .iter()
        .any(|d| d.card_id == "boundary"));
}

#[test]
fn t4_s3_red_link_pool_triage_and_anchor_promotion() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    let dag1 = build_dag_report(store.concepts(), store.logic_cards());
    assert!(!dag1.red_links.is_empty());
    let top_term = dag1.red_links[0].term.clone();

    // First attempt: anchor missing observableCriterion & missing boundaries -> blocked
    let bad_claim = ConceptCard {
        id: "claimed_top".to_string(),
        title: top_term.clone(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "主体对外界物理刺激的直接接收能力。".to_string(),
        anchor_criterion: String::new(),
        examples: vec![],
        dialogues: vec![],
        raw_markdown: None,
    };
    store.save_concept(None, bad_claim).unwrap();
    let dag2 = build_dag_report(store.concepts(), store.logic_cards());
    let val2 = validate_corpus(store.concepts(), store.logic_cards(), &dag2);
    assert!(!val2.can_submit);

    // Fix: add observableCriterion + positive/negative boundaries + all 4 dialogue types
    let fixed_claim = ConceptCard {
        id: "claimed_top".to_string(),
        title: top_term.clone(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "主体对外界物理刺激的直接接收能力。".to_string(),
        anchor_criterion: "给予可控强度光脉冲刺激，记录接收端电位是否出现对应变化。".to_string(),
        examples: vec![
            BoundaryExample {
                id: "ex_neg".into(),
                kind: ExampleKind::Negative,
                content: "未连接任何传感元件的木块".into(),
                reason: "对外部输入不产生可测响应".into(),
            },
            BoundaryExample {
                id: "ex_pos".into(),
                kind: ExampleKind::Positive,
                content: "光电二极管在光照增强时输出电流增大".into(),
                reason: "接收刺激并产生可测输出".into(),
            },
        ],
        dialogues: vec![
            DialogueBranch {
                id: "d1".into(),
                title: "下钻".into(),
                branch_type: DialogueType::RecursiveUnpacking,
                turns: vec![
                    DialogueTurn { id: "1".into(), role: DialogueRole::User, content: "如何测量？".into() },
                    DialogueTurn { id: "2".into(), role: DialogueRole::Assistant, content: "通过电平差。".into() },
                ],
            },
            DialogueBranch {
                id: "d2".into(),
                title: "压测".into(),
                branch_type: DialogueType::BoundaryProbe,
                turns: vec![
                    DialogueTurn { id: "3".into(), role: DialogueRole::User, content: "弱刺激呢？".into() },
                    DialogueTurn { id: "4".into(), role: DialogueRole::Assistant, content: "低于阈值不触发。".into() },
                ],
            },
            DialogueBranch {
                id: "d3".into(),
                title: "切割".into(),
                branch_type: DialogueType::Disambiguation,
                turns: vec![
                    DialogueTurn { id: "5".into(), role: DialogueRole::User, content: "与理解的区别？".into() },
                    DialogueTurn { id: "6".into(), role: DialogueRole::Assistant, content: "仅负责接收输入。".into() },
                ],
            },
            DialogueBranch {
                id: "d4".into(),
                title: "去标签".into(),
                branch_type: DialogueType::DeLabeling,
                turns: vec![
                    DialogueTurn { id: "7".into(), role: DialogueRole::User, content: "不谈灵性？".into() },
                    DialogueTurn { id: "8".into(), role: DialogueRole::Assistant, content: "只看可测物理响应。".into() },
                ],
            },
        ],
        raw_markdown: None,
    };
    store.save_concept(Some("claimed_top"), fixed_claim).unwrap();
    let dag3 = build_dag_report(store.concepts(), store.logic_cards());
    let val3 = validate_corpus(store.concepts(), store.logic_cards(), &dag3);
    assert!(val3.can_submit);
    assert!(!dag3.red_links.iter().any(|r| r.term == top_term));
}

#[test]
fn t4_s4_dual_mode_editing_and_logic_axiom_composition() {
    let ws = TempWorkspace::from_seed();
    let card = LogicCard {
        id: "logic_s4_axiom".to_string(),
        title: "复合公理三段验证".to_string(),
        category: LogicType::ConceptAxiomDeduction,
        related_concepts: vec!["knowledge".into(), "stability".into(), "utilization".into()],
        premise: "已知规则在 [[环境]] 中具备 [[稳定]] 性，但主体从未调用。".to_string(),
        steps: vec![
            "引用 [[利用]] 定义：必须发生主动调用并提升结果效率。".to_string(),
            "因未调用，规则未转化为实际结果改进。".to_string(),
            "对照 [[知识]] 定义：未同时满足稳定与利用。".to_string(),
        ],
        conclusion: "当前不构成该主体的有效 [[知识]]。".to_string(),
        raw_markdown: None,
    };
    let md = serialize_logic_markdown(&card);
    ws.write_logic("logic_s4_axiom.md", &md);
    let reparsed = parse_logic_markdown(&ws.read_file("logic/logic_s4_axiom.md"), Some("logic_s4_axiom")).unwrap();
    assert_eq!(reparsed.steps.len(), 3);

    let store = WorkspaceStore::open(ws.root(), None).unwrap();
    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let bundle = build_export_datasets(store.concepts(), store.logic_cards(), &dag, &val);
    assert!(bundle.logic_reasoning_jsonl.contains("logic_s4_axiom"));
    assert!(bundle.dataset_merged_jsonl.contains("复合公理三段验证"));
}

#[tokio::test]
async fn t4_s5_github_device_flow_fork_branch_batch_commit_pr_poll() {
    let mut scenario = MockGitScenario::default();
    scenario.device_token_sequence = vec![
        json!({"error": "authorization_pending"}),
        json!({"error": "slow_down", "interval": 0}),
        json!({"access_token": "gho_s5_final_token"}),
    ];
    scenario.fork_status = 202;
    scenario.fork_poll_404_count = 2;
    scenario.pr_state = "closed".to_string();
    scenario.pr_merged = true;

    let (server, state) = start_stateful_mock_server(scenario);
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        oauth_client_id: "mock_cid".into(),
        api_base_url: Some(server.base_url()),
        oauth_base_url: Some(server.base_url()),
        ..Default::default()
    };
    let client = GitHostClient::new().unwrap();

    let dev = client.request_github_device_code(&cfg).await.unwrap();
    let mut saw_pending = false;
    let mut saw_slow_down = false;
    let mut token = String::new();
    for _ in 0..5 {
        match client.poll_github_device_token(&cfg, &dev.device_code).await.unwrap() {
            DeviceTokenPoll::Pending { slow_down, .. } => {
                if slow_down {
                    saw_slow_down = true;
                } else {
                    saw_pending = true;
                }
            }
            DeviceTokenPoll::Authorized { access_token, .. } => {
                token = access_token;
                break;
            }
        }
    }
    assert!(saw_pending && saw_slow_down);
    assert_eq!(token, "gho_s5_final_token");

    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    store
        .save_concept(
            None,
            make_concept("perception", "感知", ConceptStatus::Anchor, "接收输入。", "电平差"),
        )
        .unwrap();
    store
        .save_concept(
            None,
            make_concept("memory", "记忆", ConceptStatus::Anchor, "留存状态。", "读取缓存"),
        )
        .unwrap();

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let rec = client
        .submit_contribution_pr(&cfg, &token, &store.compute_draft_changes(), &dag, &val, |_| {})
        .await
        .unwrap();
    assert!(rec.branch_name.starts_with("contrib/"));
    assert_eq!(state.lock().unwrap().committed_files.len(), 2);

    let refreshed = client
        .fetch_pr_status(&cfg, &token, rec.pr_number.unwrap())
        .await
        .unwrap();
    assert_eq!(refreshed.status, ContributionStatus::Merged);
}

#[tokio::test]
async fn t4_s6_gitee_config_switch_new_and_update_files_and_409_recovery() {
    let mut scenario = MockGitScenario::default();
    scenario.upstream_owner = "custom-org".into();
    scenario.upstream_repo = "CustomTree".into();
    scenario.base_branch = "develop".into();
    scenario.existing_files.insert(
        "concepts/knowledge.md".into(),
        ("sha_existing_k".into(), "---\nid: knowledge\n---\n".into()),
    );
    let (server, state) = start_stateful_mock_server(scenario);
    let cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "custom-org".into(),
        repo: "CustomTree".into(),
        base_branch: "develop".into(),
        token: "gitee_tok".into(),
        username: "mock-contributor".into(),
        api_base_url: Some(format!("{}/api/v5", server.base_url())),
        oauth_base_url: Some(server.base_url()),
        ..Default::default()
    };

    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    store
        .save_concept(
            None,
            make_concept("new_term", "新词条", ConceptStatus::Anchor, "新增定义。", "可测"),
        )
        .unwrap();
    let mut k = store.concepts().iter().find(|c| c.id == "knowledge").unwrap().clone();
    k.definition = "更新后的 [[人]] 对 [[环境]] 的 [[稳定]] [[利用]] 规则。".into();
    store.save_concept(Some("knowledge"), k).unwrap();

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let client = GitHostClient::new().unwrap();
    let rec = client
        .submit_contribution_pr(&cfg, &cfg.token, &store.compute_draft_changes(), &dag, &val, |_| {})
        .await
        .unwrap();
    assert_eq!(rec.platform, GitPlatform::Gitee);
    assert_eq!(state.lock().unwrap().committed_files.len(), 2);

    // Now simulate 409 conflict and verify Chinese error recovery
    state.lock().unwrap().gitee_contents_conflict_status = Some(409);
    let conflict_err = client
        .submit_contribution_pr(&cfg, &cfg.token, &store.compute_draft_changes(), &dag, &val, |_| {})
        .await
        .expect_err("expected 409 error");
    assert!(conflict_err
        .to_string()
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
}

#[tokio::test]
async fn t4_s9_upstream_sync_conflict_selective_revert_and_pr() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();

    // Local edits on two cards: knowledge (will conflict/revert) and new_clean (will keep)
    let mut k = store.concepts().iter().find(|c| c.id == "knowledge").unwrap().clone();
    k.definition = "本地暂存修改的 [[经验]] 总结。".to_string();
    store.save_concept(Some("knowledge"), k).unwrap();
    store
        .save_concept(
            None,
            make_concept("clean_local", "干净新增", ConceptStatus::Anchor, "独立新增词条。", "可观测"),
        )
        .unwrap();

    let mut scenario = MockGitScenario::default();
    scenario.upstream_files.insert(
        "concepts/knowledge.md".into(),
        fs::read_to_string(ws.root().join("concepts/knowledge.md")).unwrap(),
    );
    scenario.upstream_files.insert(
        "concepts/remote_added.md".into(),
        serialize_concept_markdown(&make_concept(
            "remote_added",
            "远端新增",
            ConceptStatus::Anchor,
            "来自上游同步的新增词条。",
            "远端可测判据",
        )),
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
    let outcome = store.apply_synced_snapshot(snap, false).unwrap();
    assert!(outcome.preserved_dirty_ids.contains(&"knowledge".to_string()));
    assert!(store.concepts().iter().any(|c| c.id == "remote_added"));

    // Selectively revert knowledge while keeping clean_local
    store.revert_concept_draft("knowledge").unwrap();
    assert_eq!(store.compute_draft_changes().len(), 1);
    assert_eq!(store.compute_draft_changes()[0].card_id, "clean_local");

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let bundle = build_export_datasets(store.concepts(), store.logic_cards(), &dag, &val);
    assert!(bundle.concepts_qa_jsonl.contains("remote_added"));
    assert!(bundle.concepts_qa_jsonl.contains("clean_local"));

    let _rec = client
        .submit_contribution_pr(&cfg, &cfg.token, &store.compute_draft_changes(), &dag, &val, |_| {})
        .await
        .unwrap();
    assert_eq!(state.lock().unwrap().committed_files.len(), 1);
    assert_eq!(state.lock().unwrap().committed_files[0].1, "concepts/clean_local.md");
}
