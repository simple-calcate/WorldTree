use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde_json::{Value, json};
use std::fs;
use std::time::Duration;
use tempfile::tempdir;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use worldtree_core::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, ContributionStatus, DeviceTokenPoll,
    DiffLineKind, ExampleKind, GitClientOptions, GitPlatform, LogicCard, LogicType, RepoConfig,
    StepStatus,
};
use worldtree_tauri_lib::commands::{
    AppStateCore, ImportedMarkdownFile, claim_redlink_impl, delete_concept_card_impl,
    delete_logic_card_impl, diff_card_draft_impl, exchange_gitee_oauth_code_impl,
    export_corpus_dir_impl, export_jsonl_bundle_impl, gitee_oauth_authorize_url_impl,
    github_device_code_poll_impl, github_device_code_start_impl, import_corpus_dir_impl,
    import_markdown_files_impl, load_workspace_state_impl, refresh_contribution_statuses_impl,
    reset_to_seed_impl, revert_all_drafts_impl, revert_draft_impl, save_concept_card_impl,
    save_logic_card_impl, save_repo_config_impl, set_workspace_dir_impl, submit_pr_impl,
    sync_upstream_corpus_impl,
};

fn fast_git_options() -> GitClientOptions {
    GitClientOptions {
        fork_poll_attempts: 3,
        fork_poll_interval: Duration::from_millis(20),
        request_timeout: Duration::from_secs(5),
    }
}

fn make_concept(id: &str, title: &str, def: &str) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: def.to_string(),
        anchor_criterion: String::new(),
        examples: vec![BoundaryExample {
            id: format!("ex_{id}"),
            kind: ExampleKind::Negative,
            content: "不符合边界条件的情况。".to_string(),
            reason: "未满足核心依赖约束。".to_string(),
        }],
        dialogues: vec![],
        raw_markdown: None,
    }
}

#[test]
fn sandbox_seed_boot_crud_diff_revert_and_persistence() {
    let tmp = tempdir().unwrap();
    let app_data = tmp.path().join("appdata");
    let exports = tmp.path().join("exports");

    {
        let core = AppStateCore::open(app_data.clone(), exports.clone()).unwrap();
        let initial = load_workspace_state_impl(&core).unwrap();
        assert_eq!(initial.concepts.len(), 8);
        assert_eq!(initial.logic_cards.len(), 3);
        assert!(initial.draft_changes.is_empty());
        assert!(app_data.join("workspace/concepts/knowledge.md").is_file());
        assert!(app_data.join("workspace/logic/logic_knowledge_desert.md").is_file());

        // Claim a redlink or create a concept referencing one
        let custom = make_concept("probe_concept", "测试概念", "基于 [[经验]] 与 [[待认领新词]]。");
        let after_save = save_concept_card_impl(&core, None, custom).unwrap();
        assert_eq!(after_save.concepts.len(), 9);
        assert!(after_save
            .draft_changes
            .iter()
            .any(|d| d.card_id == "probe_concept"));

        let claimed = claim_redlink_impl(&core, "待认领新词".to_string()).unwrap();
        assert_eq!(claimed.card.title, "待认领新词");
        assert_eq!(claimed.state.concepts.len(), 10);

        let diff =
            diff_card_draft_impl(&core, CardType::Concept, "probe_concept".to_string()).unwrap();
        assert!(diff.iter().any(|l| l.kind == DiffLineKind::Added));

        // Save repo config
        let mut cfg = claimed.state.repo_config.clone();
        cfg.owner = "alice".to_string();
        cfg.repo = "worldtree".to_string();
        let after_cfg = save_repo_config_impl(&core, cfg).unwrap();
        assert_eq!(after_cfg.repo_config.owner, "alice");
    }

    // Reopen from same app_data_dir -> drafts & repo_config persist across restart
    let reopened = AppStateCore::open(app_data.clone(), exports.clone()).unwrap();
    let state = load_workspace_state_impl(&reopened).unwrap();
    assert_eq!(state.concepts.len(), 10);
    assert_eq!(state.repo_config.owner, "alice");
    assert_eq!(state.draft_changes.len(), 2);

    // Revert single draft
    let after_revert_one =
        revert_draft_impl(&reopened, CardType::Concept, "probe_concept".to_string()).unwrap();
    assert_eq!(after_revert_one.concepts.len(), 9);
    assert_eq!(after_revert_one.draft_changes.len(), 1);

    // Logic card CRUD & revert all
    let logic = LogicCard {
        id: "logic_test_case".to_string(),
        title: "测试推理".to_string(),
        category: LogicType::Deduction,
        related_concepts: vec!["knowledge".to_string()],
        premise: "前提条件".to_string(),
        steps: vec!["第一步依据 [[知识]]".to_string(), "第二步得出结论".to_string()],
        conclusion: "成立。".to_string(),
        raw_markdown: None,
    };
    let after_logic = save_logic_card_impl(&reopened, None, logic).unwrap();
    assert_eq!(after_logic.logic_cards.len(), 4);

    let after_del_logic =
        delete_logic_card_impl(&reopened, "logic_test_case".to_string()).unwrap();
    assert_eq!(after_del_logic.logic_cards.len(), 3);

    let after_revert_all = revert_all_drafts_impl(&reopened).unwrap();
    assert!(after_revert_all.draft_changes.is_empty());
    assert_eq!(after_revert_all.concepts.len(), 8);

    // Delete & reset to seed
    let after_del = delete_concept_card_impl(&reopened, "knowledge".to_string()).unwrap();
    assert_eq!(after_del.concepts.len(), 7);
    let after_reset = reset_to_seed_impl(&reopened).unwrap();
    assert_eq!(after_reset.concepts.len(), 8);
    assert!(after_reset.draft_changes.is_empty());

    // Switch workspace directory & verify persistence
    let ws2 = tmp.path().join("workspace_two");
    let switched = set_workspace_dir_impl(&reopened, ws2.to_string_lossy().to_string()).unwrap();
    assert_eq!(switched.workspace_dir, ws2.to_string_lossy());
    assert!(ws2.join("concepts/knowledge.md").is_file());
    let reopened2 = AppStateCore::open(app_data, exports).unwrap();
    assert_eq!(
        load_workspace_state_impl(&reopened2).unwrap().workspace_dir,
        ws2.to_string_lossy()
    );
}

#[test]
fn rejects_path_traversal_and_unsafe_ids() {
    let tmp = tempdir().unwrap();
    let app_data = tmp.path().join("appdata");
    let exports = tmp.path().join("exports");
    let core = AppStateCore::open(app_data, exports).unwrap();

    let bad_concept = make_concept("../escape", "越界", "测试");
    assert!(save_concept_card_impl(&core, None, bad_concept).is_err());
    assert!(!tmp.path().join("escape.md").exists());

    let bad_concept2 = make_concept("sub/escape", "越界2", "测试");
    assert!(save_concept_card_impl(&core, None, bad_concept2).is_err());

    let valid = make_concept("safe_card", "安全卡片", "基于 [[经验]]。");
    assert!(save_concept_card_impl(&core, Some("..\\bad".to_string()), valid).is_err());

    let mut bad_cfg = load_workspace_state_impl(&core).unwrap().repo_config;
    bad_cfg.concepts_dir = "../../etc".to_string();
    assert!(save_repo_config_impl(&core, bad_cfg).is_err());

    let bad_import = vec![ImportedMarkdownFile {
        kind: CardType::Concept,
        filename: "../../pwn.md".to_string(),
        content: "---\nid: pwn\ntitle: pwn\n---\n".to_string(),
    }];
    assert!(import_markdown_files_impl(&core, bad_import).is_err());
    assert!(set_workspace_dir_impl(&core, "../outside".to_string()).is_err());
    assert!(set_workspace_dir_impl(&core, "..\\outside".to_string()).is_err());
    assert!(set_workspace_dir_impl(&core, "sub\\..\\outside".to_string()).is_err());
    assert!(worldtree_tauri_lib::sanitize::sanitize_dir_path("..\\outside").is_err());
}

#[tokio::test]
async fn blocks_cycle_a_b_c_a_on_submit_pr() {
    let tmp = tempdir().unwrap();
    let core = AppStateCore::open(tmp.path().join("app"), tmp.path().join("exp")).unwrap();

    save_concept_card_impl(&core, None, make_concept("cyc_a", "环甲", "依赖 [[环乙]]。")).unwrap();
    save_concept_card_impl(&core, None, make_concept("cyc_b", "环乙", "依赖 [[环丙]]。")).unwrap();
    let state = save_concept_card_impl(&core, None, make_concept("cyc_c", "环丙", "依赖 [[环甲]]。"))
        .unwrap();

    assert!(!state.dag_report.cycles.is_empty());
    assert!(!state.validation_report.can_submit);
    assert!(state.dag_report.cyclic_node_ids.contains("cyc_a"));
    assert!(state.dag_report.cyclic_node_ids.contains("cyc_b"));
    assert!(state.dag_report.cyclic_node_ids.contains("cyc_c"));

    let mut cfg = state.repo_config;
    cfg.owner = "org".to_string();
    cfg.repo = "repo".to_string();
    cfg.token = "tok".to_string();
    save_repo_config_impl(&core, cfg).unwrap();

    let err = submit_pr_impl(&core, None, |_| {})
        .await
        .expect_err("cycle must block submit_pr");
    assert!(err.contains("闭环") || err.contains("校验未通过"));
}

#[test]
fn export_jsonl_and_import_export_corpus_dir_and_files() {
    let tmp = tempdir().unwrap();
    let core = AppStateCore::open(tmp.path().join("app1"), tmp.path().join("exp1")).unwrap();

    let jsonl = export_jsonl_bundle_impl(&core, None, Some(true)).unwrap();
    let out_dir = std::path::Path::new(&jsonl.out_dir);
    assert!(out_dir.join("concepts_qa.jsonl").is_file());
    assert!(out_dir.join("recursive_dialogues.jsonl").is_file());
    assert!(out_dir.join("logic_reasoning.jsonl").is_file());
    assert!(out_dir.join("dataset_merged.jsonl").is_file());
    assert!(out_dir.join("export_stats.json").is_file());
    assert!(jsonl.bundle.stats.merged_samples > 0);
    for line in jsonl.bundle.dataset_merged_jsonl.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        assert!(v["messages"].is_array());
    }

    // Export corpus dir, add one new concept, and import into a second sandbox
    save_concept_card_impl(
        &core,
        None,
        make_concept("exported_extra", "导出新增", "依赖 [[经验]]。"),
    )
    .unwrap();
    let corpus_out = tmp.path().join("exported_corpus");
    let exp_res =
        export_corpus_dir_impl(&core, Some(corpus_out.to_string_lossy().to_string())).unwrap();
    assert_eq!(exp_res.concepts_count, 9);
    assert_eq!(exp_res.logic_count, 3);

    let core2 = AppStateCore::open(tmp.path().join("app2"), tmp.path().join("exp2")).unwrap();
    let imp_res =
        import_corpus_dir_impl(&core2, corpus_out.to_string_lossy().to_string()).unwrap();
    assert_eq!(imp_res.imported_concepts, 9);
    assert!(imp_res
        .state
        .concepts
        .iter()
        .any(|c| c.id == "exported_extra"));

    // Android-friendly markdown file payload import
    let md_files = vec![ImportedMarkdownFile {
        kind: CardType::Concept,
        filename: "android_pick.md".to_string(),
        content: "---\nid: android_pick\ntitle: 移动端导入\nstatus: active\n---\n\n## 直白定义\n基于 [[经验]] 的移动端导入测试。\n\n## 边界与反例\n- [反例] 空测试 — 缺少操作条件。\n".to_string(),
    }];
    let file_imp = import_markdown_files_impl(&core2, md_files).unwrap();
    assert_eq!(file_imp.imported_concepts, 1);
    assert!(file_imp
        .state
        .concepts
        .iter()
        .any(|c| c.id == "android_pick"));
}

#[tokio::test]
async fn wiremock_github_device_flow_sync_pr_and_status() {
    let server = MockServer::start().await;
    let base = server.uri();

    // 1. Device Flow start & poll
    Mock::given(method("POST"))
        .and(path("/login/device/code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "dev_123",
            "user_code": "ABCD-1234",
            "verification_uri": format!("{base}/login/device"),
            "expires_in": 900,
            "interval": 5
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .and(body_string_contains("dev_123"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "gho_mock_token",
            "token_type": "bearer"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "login": "octo_dev"
        })))
        .mount(&server)
        .await;

    let tmp = tempdir().unwrap();
    let core = AppStateCore::open_with_options(
        tmp.path().join("app"),
        tmp.path().join("exp"),
        fast_git_options(),
    )
    .unwrap();

    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "upstream-org".to_string(),
        repo: "worldtree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "cid_123".to_string(),
        oauth_client_secret: String::new(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(base.clone()),
        oauth_base_url: Some(base.clone()),
    };
    save_repo_config_impl(&core, cfg).unwrap();

    let code_info = github_device_code_start_impl(&core, None).await.unwrap();
    assert_eq!(code_info.user_code, "ABCD-1234");

    let poll = github_device_code_poll_impl(&core, code_info.device_code, None)
        .await
        .unwrap();
    assert_eq!(
        poll,
        DeviceTokenPoll::Authorized {
            access_token: "gho_mock_token".to_string(),
            username: "octo_dev".to_string(),
        }
    );
    let after_auth = load_workspace_state_impl(&core).unwrap();
    assert_eq!(after_auth.repo_config.token, "gho_mock_token");
    assert_eq!(after_auth.repo_config.username, "octo_dev");

    // 2. Sync upstream corpus (preserve dirty local draft)
    save_concept_card_impl(
        &core,
        None,
        make_concept("local_dirty", "本地草稿", "依赖 [[经验]]。"),
    )
    .unwrap();

    let remote_concept_md = "---\nid: remote_concept\ntitle: 远端概念\nstatus: anchor\n---\n\n## 直白定义\n来自远端的可观测概念。\n\n## 观测判据\n直接观测记录。\n\n## 边界与反例\n- [反例] 空想象 — 不可观测。\n";
    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/worldtree/contents/concepts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "name": "remote_concept.md",
                "type": "file",
                "url": format!("{base}/repos/upstream-org/worldtree/contents/concepts/remote_concept.md")
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/worldtree/contents/concepts/remote_concept.md"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": BASE64_STANDARD.encode(remote_concept_md)
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/worldtree/contents/logic"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let sync_res = sync_upstream_corpus_impl(&core, Some(false)).await.unwrap();
    assert_eq!(sync_res.outcome.updated_concepts, 1);
    assert!(sync_res
        .outcome
        .preserved_dirty_ids
        .contains(&"local_dirty".to_string()));
    assert!(sync_res
        .state
        .concepts
        .iter()
        .any(|c| c.id == "remote_concept"));
    assert!(sync_res
        .state
        .concepts
        .iter()
        .any(|c| c.id == "local_dirty"));

    // 3. Submit PR & refresh PR status
    Mock::given(method("GET"))
        .and(path("/repos/octo_dev/worldtree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "full_name": "octo_dev/worldtree" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/worldtree/git/ref/heads/main"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": { "sha": "sha_main_001" }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/octo_dev/worldtree/git/refs"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "ref": "refs/heads/contrib" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/octo_dev/worldtree/contents/concepts/local_dirty.md"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/repos/octo_dev/worldtree/contents/concepts/local_dirty.md"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "content": { "sha": "file_sha" } })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/upstream-org/worldtree/pulls"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "number": 42,
            "html_url": "https://github.com/upstream-org/worldtree/pull/42"
        })))
        .mount(&server)
        .await;

    let mut progress_snapshots = Vec::new();
    let pr_outcome = submit_pr_impl(&core, None, |steps| {
        progress_snapshots.push(steps.to_vec());
    })
    .await
    .unwrap();

    assert_eq!(pr_outcome.record.pr_number, Some(42));
    assert!(pr_outcome.state.draft_changes.is_empty());
    assert!(!progress_snapshots.is_empty());
    let final_steps = progress_snapshots.last().unwrap();
    assert!(final_steps.iter().all(|s| s.status == StepStatus::Done));

    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/worldtree/pulls/42"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "number": 42,
            "state": "closed",
            "merged": true,
            "merged_at": "2026-12-03T12:00:00Z",
            "title": "PR #42",
            "html_url": "https://github.com/upstream-org/worldtree/pull/42",
            "head": { "ref": "contrib/local_dirty" }
        })))
        .mount(&server)
        .await;

    let refreshed = refresh_contribution_statuses_impl(&core).await.unwrap();
    assert_eq!(refreshed.contributions[0].status, ContributionStatus::Merged);
}

#[tokio::test]
async fn wiremock_gitee_oauth_code_and_submit_pr_with_branch() {
    let server = MockServer::start().await;
    let base = server.uri();

    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "gitee_tok_999"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "login": "gitee_user"
        })))
        .mount(&server)
        .await;

    let tmp = tempdir().unwrap();
    let core = AppStateCore::open_with_options(
        tmp.path().join("app"),
        tmp.path().join("exp"),
        fast_git_options(),
    )
    .unwrap();

    let cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "gitee-org".to_string(),
        repo: "worldtree".to_string(),
        base_branch: "master".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "g_cid".to_string(),
        oauth_client_secret: "g_csec".to_string(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(base.clone()),
        oauth_base_url: Some(base.clone()),
    };
    save_repo_config_impl(&core, cfg).unwrap();

    let auth_url = gitee_oauth_authorize_url_impl(
        &core,
        "http://127.0.0.1:4321/cb".to_string(),
        "st_1".to_string(),
    )
    .unwrap();
    assert!(auth_url.contains("client_id=g_cid"));

    let ident = exchange_gitee_oauth_code_impl(
        &core,
        "code_abc".to_string(),
        "http://127.0.0.1:4321/cb".to_string(),
    )
    .await
    .unwrap();
    assert_eq!(ident.access_token, "gitee_tok_999");
    assert_eq!(ident.username, "gitee_user");

    save_concept_card_impl(
        &core,
        None,
        make_concept("gitee_card", "码云概念", "依赖 [[经验]]。"),
    )
    .unwrap();

    Mock::given(method("GET"))
        .and(path("/repos/gitee_user/worldtree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "full_name": "gitee_user/worldtree" })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/gitee_user/worldtree/branches"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "name": "contrib" })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/gitee_user/worldtree/contents/concepts/gitee_card.md"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/gitee_user/worldtree/contents/concepts/gitee_card.md"))
        .and(body_string_contains("\"branch\""))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "content": { "sha": "g_sha" } })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/gitee-org/worldtree/pulls"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "number": 7,
            "html_url": "https://gitee.com/gitee-org/worldtree/pulls/7"
        })))
        .mount(&server)
        .await;

    let pr_res = submit_pr_impl(&core, None, |_| {}).await.unwrap();
    assert_eq!(pr_res.record.pr_number, Some(7));
    assert!(pr_res.state.draft_changes.is_empty());

    // Also verify physical state file written cleanly
    assert!(tmp.path().join("app/workspace/.worldtree/state.json").is_file());
    assert!(fs::read_to_string(tmp.path().join("app/workspace/.worldtree/state.json"))
        .unwrap()
        .contains("gitee_user"));
}

#[test]
fn rejects_colliding_card_id_renames_and_preserves_files() {
    let tmp = tempdir().unwrap();
    let app_data = tmp.path().join("appdata");
    let exports = tmp.path().join("exports");
    let core = AppStateCore::open(app_data.clone(), exports).unwrap();

    let initial = load_workspace_state_impl(&core).unwrap();
    assert!(initial.concepts.len() >= 2);
    assert!(initial.logic_cards.len() >= 2);

    let first_c = initial.concepts[0].clone();
    let second_c = initial.concepts[1].clone();
    let first_c_path = app_data
        .join("workspace/concepts")
        .join(format!("{}.md", first_c.id));
    let second_c_path = app_data
        .join("workspace/concepts")
        .join(format!("{}.md", second_c.id));
    let first_c_disk_before = fs::read_to_string(&first_c_path).unwrap();
    let second_c_disk_before = fs::read_to_string(&second_c_path).unwrap();

    // 1. Renaming second concept onto first concept's ID must fail cleanly
    let mut colliding_concept = second_c.clone();
    colliding_concept.id = first_c.id.clone();
    colliding_concept.title = "被覆盖的概念标题".to_string();
    let err_rename = save_concept_card_impl(&core, Some(second_c.id.clone()), colliding_concept)
        .expect_err("colliding concept ID rename must fail");
    assert!(err_rename.contains(&first_c.id));
    assert!(err_rename.contains("已存在"));

    // 2. Creating a new concept with original_id = None onto an existing ID must also fail
    let dup_new = make_concept(&first_c.id, "重复新建", "依赖 [[经验]]。");
    assert!(save_concept_card_impl(&core, None, dup_new).is_err());

    // 3. Auto-slugifying an empty ID onto an existing ID ("知识" -> "knowledge") must fail
    if initial.concepts.iter().any(|c| c.id == "knowledge") && second_c.id != "knowledge" {
        let mut slug_colliding = second_c.clone();
        slug_colliding.id = String::new();
        slug_colliding.title = "知识".to_string();
        assert!(save_concept_card_impl(&core, Some(second_c.id.clone()), slug_colliding).is_err());
    }

    let after_c = load_workspace_state_impl(&core).unwrap();
    assert_eq!(after_c.concepts.len(), initial.concepts.len());
    let unique_c_ids: std::collections::HashSet<&str> =
        after_c.concepts.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(unique_c_ids.len(), after_c.concepts.len());
    assert_eq!(fs::read_to_string(&first_c_path).unwrap(), first_c_disk_before);
    assert_eq!(fs::read_to_string(&second_c_path).unwrap(), second_c_disk_before);

    // 4. Logic card rename & create collision checks
    let first_l = initial.logic_cards[0].clone();
    let second_l = initial.logic_cards[1].clone();
    let first_l_path = app_data
        .join("workspace/logic")
        .join(format!("{}.md", first_l.id));
    let second_l_path = app_data
        .join("workspace/logic")
        .join(format!("{}.md", second_l.id));
    let first_l_disk_before = fs::read_to_string(&first_l_path).unwrap();
    let second_l_disk_before = fs::read_to_string(&second_l_path).unwrap();

    let mut colliding_logic = second_l.clone();
    colliding_logic.id = first_l.id.clone();
    colliding_logic.title = "被覆盖的逻辑标题".to_string();
    let err_logic = save_logic_card_impl(&core, Some(second_l.id.clone()), colliding_logic)
        .expect_err("colliding logic ID rename must fail");
    assert!(err_logic.contains(&first_l.id));
    assert!(err_logic.contains("已存在"));

    let mut dup_new_logic = second_l.clone();
    dup_new_logic.id = first_l.id.clone();
    assert!(save_logic_card_impl(&core, None, dup_new_logic).is_err());

    let after_l = load_workspace_state_impl(&core).unwrap();
    assert_eq!(after_l.logic_cards.len(), initial.logic_cards.len());
    let unique_l_ids: std::collections::HashSet<&str> =
        after_l.logic_cards.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(unique_l_ids.len(), after_l.logic_cards.len());
    assert_eq!(fs::read_to_string(&first_l_path).unwrap(), first_l_disk_before);
    assert_eq!(fs::read_to_string(&second_l_path).unwrap(), second_l_disk_before);
}

#[tokio::test]
async fn t5_submit_pr_preserves_concurrent_edits_and_workspace_switch_isolation() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"login": "org"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/git/ref/heads/main"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"object": {"sha": "sha_main"}})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/org/repo/git/refs"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"ref": "refs/heads/c"})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/repos/org/repo/contents/concepts/card_a.md"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/repos/org/repo/contents/concepts/card_a.md"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"content": {"sha": "s1"}})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/repos/org/repo/pulls"))
        .respond_with(
            ResponseTemplate::new(201)
                .set_delay(Duration::from_millis(200))
                .set_body_json(json!({
                    "number": 901,
                    "html_url": "https://github.com/org/repo/pull/901"
                })),
        )
        .mount(&server)
        .await;

    // Part 1: Concurrent edit to card_b while card_a PR submission is in flight
    let tmp1 = tempdir().unwrap();
    let core1 = std::sync::Arc::new(
        AppStateCore::open_with_options(
            tmp1.path().join("app"),
            tmp1.path().join("exp"),
            fast_git_options(),
        )
        .unwrap(),
    );
    let mut cfg = load_workspace_state_impl(&core1).unwrap().repo_config;
    cfg.owner = "org".into();
    cfg.repo = "repo".into();
    cfg.token = "tok".into();
    cfg.api_base_url = Some(server.uri());
    cfg.oauth_base_url = Some(server.uri());
    save_repo_config_impl(&core1, cfg).unwrap();

    save_concept_card_impl(
        &core1,
        None,
        make_concept("card_a", "并发卡片甲", "依赖 [[经验]]。"),
    )
    .unwrap();

    let core1_bg = core1.clone();
    let submit_handle = tokio::spawn(async move { submit_pr_impl(&core1_bg, None, |_| {}).await });

    tokio::time::sleep(Duration::from_millis(40)).await;
    save_concept_card_impl(
        &core1,
        None,
        make_concept("card_b", "并发卡片乙", "依赖 [[人]]。"),
    )
    .unwrap();

    let outcome = submit_handle.await.unwrap().expect("submit_pr succeeds");
    assert_eq!(outcome.record.pr_number, Some(901));
    assert!(
        !outcome.state.draft_changes.iter().any(|d| d.card_id == "card_a"),
        "committed card_a should no longer be dirty"
    );
    assert!(
        outcome.state.draft_changes.iter().any(|d| d.card_id == "card_b"),
        "concurrent edit card_b must remain in draft_changes"
    );

    // Part 2: Workspace switch to ws2 while ws1 PR submission is in flight
    let tmp2 = tempdir().unwrap();
    let core2 = std::sync::Arc::new(
        AppStateCore::open_with_options(
            tmp2.path().join("app"),
            tmp2.path().join("exp"),
            fast_git_options(),
        )
        .unwrap(),
    );
    let mut cfg2 = load_workspace_state_impl(&core2).unwrap().repo_config;
    cfg2.owner = "org".into();
    cfg2.repo = "repo".into();
    cfg2.token = "tok".into();
    cfg2.api_base_url = Some(server.uri());
    cfg2.oauth_base_url = Some(server.uri());
    save_repo_config_impl(&core2, cfg2).unwrap();
    save_concept_card_impl(
        &core2,
        None,
        make_concept("card_a", "旧工作区卡片", "依赖 [[经验]]。"),
    )
    .unwrap();

    let core2_bg = core2.clone();
    let submit_handle2 = tokio::spawn(async move { submit_pr_impl(&core2_bg, None, |_| {}).await });

    tokio::time::sleep(Duration::from_millis(40)).await;
    let ws2_dir = tmp2.path().join("ws2");
    set_workspace_dir_impl(&core2, ws2_dir.to_string_lossy().to_string()).unwrap();
    save_concept_card_impl(
        &core2,
        None,
        make_concept("ws2_draft", "新工作区草稿", "依赖 [[人]]。"),
    )
    .unwrap();

    let outcome2 = submit_handle2
        .await
        .unwrap()
        .expect("submit_pr completes cleanly after workspace switch");
    assert_eq!(outcome2.record.pr_number, Some(901));
    let ws2_state = load_workspace_state_impl(&core2).unwrap();
    assert!(
        ws2_state.draft_changes.iter().any(|d| d.card_id == "ws2_draft"),
        "ws2 local draft must NOT be marked committed by ws1 PR"
    );
    assert!(
        ws2_state.contributions.is_empty(),
        "ws2 contribution history must NOT receive ws1 PR record"
    );
}
