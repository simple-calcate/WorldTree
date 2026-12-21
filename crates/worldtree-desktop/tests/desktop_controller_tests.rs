use std::fs;
use tempfile::TempDir;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};
use worldtree_core::{
    CardType, ConceptStatus, ContributionStatus, DeviceTokenPoll, DraftAction, ExampleKind,
    GITEE_NO_DEVICE_FLOW_NOTICE, GitClientOptions, GitPlatform, LogicType, RepoConfig,
    serialize_concept_markdown, slugify_term,
};
use worldtree_desktop::{
    DesktopAppController, DesktopConfig, EditorMode, EditorTarget, GraphViewMode, LayoutDirection,
    MAX_ZOOM, MIN_ZOOM, ViewportState, apply_bracket_suggestion, build_open_browser_command_for_os,
    detect_bracket_trigger, disambiguate_id, query_bracket_suggestions, should_sync_text,
    validate_http_browser_url, verify_no_node_overlap,
};

fn open_isolated_controller(ws_dir: &std::path::Path, cfg_file: &std::path::Path) -> DesktopAppController {
    DesktopAppController::open(Some(ws_dir), Some(cfg_file)).expect("open controller")
}

#[test]
fn config_persistence_and_workspace_switch_preserves_state_on_error() {
    let tmp = TempDir::new().unwrap();
    let ws1 = tmp.path().join("ws1");
    let ws2 = tmp.path().join("ws2");
    let cfg_path = tmp.path().join("desktop_config.json");
    let bad_file = tmp.path().join("not_a_dir.txt");
    fs::write(&bad_file, "hello").unwrap();

    let mut ctrl = open_isolated_controller(&ws1, &cfg_path);
    assert_eq!(ctrl.store.concepts().len(), 8);
    assert_eq!(ctrl.store.logic_cards().len(), 3);

    // Switching to an invalid path (file instead of directory) must fail with Chinese error
    // AND preserve ws1 state completely.
    let err = ctrl.switch_workspace(&bad_file).unwrap_err();
    assert!(
        err.to_string().contains("文件") || err.to_string().contains("目录"),
        "expected plain Chinese error, got: {err}"
    );
    assert_eq!(ctrl.store.root_dir(), ws1.as_path());
    assert_eq!(ctrl.store.concepts().len(), 8);

    // Valid switch persists workspace_dir + recent_workspaces into DesktopConfig
    ctrl.switch_workspace(&ws2).unwrap();
    assert_eq!(ctrl.store.root_dir(), ws2.as_path());
    let reloaded_cfg = DesktopConfig::load_or_default(&cfg_path).unwrap();
    assert!(reloaded_cfg.workspace_dir.is_some());
    assert!(!reloaded_cfg.recent_workspaces.is_empty());

    // Reopening from config only (without explicit workspace) resumes ws2
    let reopened = DesktopAppController::open(None, Some(&cfg_path)).unwrap();
    assert_eq!(
        fs::canonicalize(reopened.store.root_dir()).unwrap(),
        fs::canonicalize(&ws2).unwrap()
    );
}

#[test]
fn sugiyama_layout_no_overlap_subtree_global_redlink_and_cycle_flags() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);

    // Subtree & Global across all 3 directions must never overlap
    for mode in [
        GraphViewMode::Subtree,
        GraphViewMode::GlobalTopology,
        GraphViewMode::RedLinkPool,
    ] {
        ctrl.set_graph_view_mode(mode);
        for dir in [
            LayoutDirection::LeftToRight,
            LayoutDirection::BottomToTop,
            LayoutDirection::TopToBottom,
        ] {
            ctrl.set_layout_direction(dir);
            assert!(
                verify_no_node_overlap(&ctrl.graph_layout),
                "overlap detected in mode={mode:?}, dir={dir:?}"
            );
            assert!(!ctrl.graph_layout.nodes.is_empty());
        }
    }

    // Subtree hops=1 has <= GlobalTopology node count
    ctrl.set_graph_view_mode(GraphViewMode::GlobalTopology);
    let global_count = ctrl.graph_layout.nodes.len();
    ctrl.set_graph_view_mode(GraphViewMode::Subtree);
    ctrl.set_subtree_hops(1);
    let hop1_count = ctrl.graph_layout.nodes.len();
    assert!(hop1_count <= global_count);

    // Red-link pool is sorted descending by citation_count
    let citations: Vec<usize> = ctrl
        .preview_dag
        .red_links
        .iter()
        .map(|r| r.citation_count)
        .collect();
    let mut sorted = citations.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(citations, sorted);

    // Viewport clamping & NaN guards
    let mut vp = ViewportState::default();
    vp.zoom_by(100.0, 200.0, 200.0);
    assert!((vp.zoom - MAX_ZOOM).abs() < 1e-4);
    vp.zoom_by(0.001, 200.0, 200.0);
    assert!((vp.zoom - MIN_ZOOM).abs() < 1e-4);
    vp.pan_by(f32::NAN, f32::INFINITY);
    assert!(vp.pan_x.is_finite() && vp.pan_y.is_finite());
    vp.fit_to_bounds(0.0, -5.0, 800.0, 600.0);
    assert_eq!(vp.zoom, 1.0);
    vp.fit_to_bounds(
        ctrl.graph_layout.bounds_width,
        ctrl.graph_layout.bounds_height,
        900.0,
        600.0,
    );
    assert!(vp.zoom >= MIN_ZOOM && vp.zoom <= MAX_ZOOM);

    // Claim red-link idempotency
    let red_term = ctrl.preview_dag.red_links[0].term.clone();
    let claimed1 = ctrl.claim_redlink_and_focus(&red_term).unwrap();
    let count_after_first = ctrl.store.concepts().len();
    let claimed2 = ctrl.claim_redlink_and_focus(&red_term).unwrap();
    assert_eq!(claimed1.id, claimed2.id);
    assert_eq!(ctrl.store.concepts().len(), count_after_first);
}

#[test]
fn bracket_autocomplete_trigger_filter_and_insertion() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);
    ctrl.select_concept("knowledge");

    // Single `[` must NOT trigger
    assert!(detect_bracket_trigger("这是[知识", "这是[知识".len()).is_none());
    // Closed `[[人]]` must NOT trigger
    assert!(detect_bracket_trigger("通过[[人]]实现", "通过[[人]]实现".len()).is_none());

    // Open `[[经` triggers and ranks `经验`, excluding self (`知识`)
    let sample = "通过[[经";
    let (trig, items) = ctrl
        .bracket_suggestions(sample, sample.len())
        .expect("should detect [[ trigger");
    assert_eq!(trig.query, "经");
    assert!(items.iter().any(|i| i.term == "经验"));
    assert!(!items.iter().any(|i| i.card_id == "knowledge"));

    // Apply suggestion inserts `[[经验]]` cleanly (and consumes immediate trailing `]]` if any)
    let (replaced, new_caret) = apply_bracket_suggestion("通过[[经]]获取", trig.start_byte, sample.len(), "经验");
    assert_eq!(replaced, "通过[[经验]]获取");
    assert_eq!(new_caret, "通过[[经验]]".len());

    // Query empty includes red-links too
    let all_items = query_bracket_suggestions(
        ctrl.store.concepts(),
        &ctrl.preview_dag,
        Some("knowledge"),
        "",
    );
    assert!(all_items.iter().any(|i| i.term == "人"));
}

#[test]
fn dual_mode_editor_sync_malformed_yaml_guard_and_live_cycle_blocking() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);

    // Select `person` (Anchor) and edit in Form mode -> Markdown updates in real time
    ctrl.select_concept("person");
    ctrl.update_concept_form(|b| {
        b.set_definition("具备主观感知与判断能力，且引用 [[知识]] 形成闭环。");
    });

    // Live preview immediately catches `person -> knowledge -> experience -> person` cycle!
    assert!(
        !ctrl.preview_dag.cycles.is_empty(),
        "expected cycle detected in live preview"
    );
    assert!(!ctrl.preview_validation.can_submit);
    assert!(verify_no_node_overlap(&ctrl.graph_layout));

    let submit_err = ctrl.submit_active_card_check().unwrap_err();
    assert!(
        submit_err.to_string().contains("循环") || submit_err.to_string().contains("闭环"),
        "expected cycle blocker message, got: {submit_err}"
    );

    // Malformed YAML in Markdown mode must return error WITHOUT wiping form fields
    let prev_def = match &ctrl.editor {
        EditorTarget::Concept(b) => b.card.definition.clone(),
        _ => panic!("expected concept editor"),
    };
    let bad_md = "---\nid: person\naliases: [unclosed\n---\n\n## 定义\n被破坏的正文\n";
    let md_err = ctrl.update_editor_markdown(bad_md).unwrap_err();
    assert!(md_err.contains("YAML"), "expected YAML error, got: {md_err}");
    match &ctrl.editor {
        EditorTarget::Concept(b) => {
            assert_eq!(b.card.definition, prev_def);
            assert!(b.parse_error.is_some());
        }
        _ => panic!("expected concept editor"),
    }

    // Valid Markdown restores sync and clears cycle when fixed
    let clean_card = ctrl
        .store
        .concepts()
        .iter()
        .find(|c| c.id == "person")
        .unwrap()
        .clone();
    let clean_md = serialize_concept_markdown(&clean_card);
    ctrl.set_editor_mode(EditorMode::Markdown);
    ctrl.update_editor_markdown(&clean_md).unwrap();
    assert!(ctrl.preview_dag.cycles.is_empty());
    assert!(ctrl.preview_validation.can_submit);
}

#[test]
fn draft_save_persistence_diff_and_revert() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");

    {
        let mut ctrl = open_isolated_controller(&ws, &cfg);
        ctrl.select_concept("knowledge");
        ctrl.update_concept_form(|b| {
            b.set_definition("[[人]]通过[[经验]]对[[环境]]规律进行[[稳定]][[利用]]的复合认知能力（本地草稿更新）。");
        });
        ctrl.save_active_draft().unwrap();

        let changes = ctrl.draft_changes();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].card_id, "knowledge");
        assert_eq!(changes[0].action, DraftAction::Modified);
        assert!(ctrl.active_diff().is_some());
    }

    // Reopen controller (simulates app restart): draft persists!
    let mut ctrl = open_isolated_controller(&ws, &cfg);
    let changes = ctrl.draft_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].card_id, "knowledge");

    // Add a new logic card draft too
    ctrl.new_logic("因果控制测试");
    ctrl.update_logic_form(|b| {
        b.set_category(LogicType::Causality);
        b.set_premise("在对比实验中仅改变单一变量。");
        b.update_step(0, "固定其余环境条件不变。".to_string());
        b.update_step(1, "观测结果差异并归因。".to_string());
        b.set_conclusion("可建立因果关联。");
    });
    ctrl.save_active_draft().unwrap();
    assert_eq!(ctrl.draft_changes().len(), 2);

    // Revert single concept card -> only logic draft remains
    ctrl.revert_card(CardType::Concept, "knowledge").unwrap();
    let rem = ctrl.draft_changes();
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0].card_type, CardType::Logic);

    // Revert all -> 0 drafts
    ctrl.revert_all().unwrap();
    assert!(ctrl.draft_changes().is_empty());
}

#[test]
fn export_jsonl_blocks_cycles_and_exports_when_valid() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let out_dir = tmp.path().join("exports");

    let mut ctrl = open_isolated_controller(&ws, &cfg);
    let stats = ctrl.export_jsonl_to_dir(&out_dir).unwrap();
    assert_eq!(stats.total_concepts, 8);
    assert_eq!(stats.total_logic_cards, 3);
    assert_eq!(stats.merged_samples, 28);
    assert!(out_dir.join("concepts_qa.jsonl").is_file());
    assert!(out_dir.join("recursive_dialogues.jsonl").is_file());
    assert!(out_dir.join("logic_reasoning.jsonl").is_file());
    assert!(out_dir.join("dataset_merged.jsonl").is_file());
    assert!(out_dir.join("export_stats.json").is_file());

    // Introduce a cycle -> export must refuse
    ctrl.select_concept("person");
    ctrl.update_concept_form(|b| {
        b.set_status(ConceptStatus::Active);
        b.set_definition("依赖[[知识]]构成闭环。");
        b.add_example(ExampleKind::Negative);
    });
    ctrl.save_active_draft().unwrap();
    let err = ctrl.export_jsonl_to_dir(&out_dir).unwrap_err();
    assert!(err.to_string().contains("循环") || err.to_string().contains("闭环"));
}

#[tokio::test]
async fn github_device_flow_auto_pr_and_status_refresh_mocked() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg_path = tmp.path().join("cfg.json");

    let mut ctrl = open_isolated_controller(&ws, &cfg_path);
    ctrl.set_git_client_options(GitClientOptions {
        fork_poll_attempts: 3,
        fork_poll_interval: std::time::Duration::from_millis(10),
        request_timeout: std::time::Duration::from_secs(5),
    })
    .unwrap();

    ctrl.update_repo_config(RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "upstream-org".into(),
        repo: "WorldTree".into(),
        base_branch: "main".into(),
        concepts_dir: "concepts".into(),
        logic_dir: "logic".into(),
        oauth_client_id: "gh_client_123".into(),
        oauth_client_secret: String::new(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(server.uri()),
        oauth_base_url: Some(server.uri()),
    })
    .unwrap();

    // 1. Device code + token poll + /user
    Mock::given(method("POST"))
        .and(path("/login/device/code"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "device_code": "dev_abc",
            "user_code": "ABCD-1234",
            "verification_uri": "https://github.com/login/device",
            "expires_in": 900,
            "interval": 1
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/login/oauth/access_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "gho_mock_token",
            "token_type": "bearer"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("Authorization", "Bearer gho_mock_token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "login": "alice_gh"
        })))
        .mount(&server)
        .await;

    let code_info = ctrl.start_github_device_flow().await.unwrap();
    assert_eq!(code_info.user_code, "ABCD-1234");
    let poll = ctrl.poll_github_device_flow().await.unwrap();
    assert_eq!(
        poll,
        DeviceTokenPoll::Authorized {
            access_token: "gho_mock_token".into(),
            username: "alice_gh".into()
        }
    );

    // Make a valid local draft edit
    ctrl.select_concept("knowledge");
    ctrl.update_concept_form(|b| {
        b.set_definition("[[人]]通过[[经验]]在[[环境]]中形成可[[稳定]][[利用]]的结构化认知。");
    });
    ctrl.save_active_draft().unwrap();

    // 2. Auto-PR pipeline mocks
    Mock::given(method("POST"))
        .and(path("/repos/upstream-org/WorldTree/forks"))
        .respond_with(ResponseTemplate::new(202).set_body_json(serde_json::json!({
            "full_name": "alice_gh/WorldTree"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/alice_gh/WorldTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "full_name": "alice_gh/WorldTree"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/WorldTree/git/ref/heads/main"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "object": { "sha": "sha_main_001" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/repos/alice_gh/WorldTree/git/refs"))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "ref": "refs/heads/contrib/mock"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/repos/alice_gh/WorldTree/contents/concepts/knowledge.md"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "sha": "file_sha_1"
        })))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/repos/alice_gh/WorldTree/contents/concepts/knowledge.md"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "content": { "path": "concepts/knowledge.md" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/repos/upstream-org/WorldTree/pulls"))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "number": 42,
            "html_url": "https://github.com/upstream-org/WorldTree/pull/42"
        })))
        .mount(&server)
        .await;

    let record = ctrl.submit_contribution_pr().await.unwrap();
    assert_eq!(record.pr_number, Some(42));
    assert!(ctrl.draft_changes().is_empty(), "drafts should be marked committed");
    assert_eq!(ctrl.store.contributions().len(), 1);

    // 3. Refresh PR status -> Merged
    Mock::given(method("GET"))
        .and(path("/repos/upstream-org/WorldTree/pulls/42"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "number": 42,
            "html_url": "https://github.com/upstream-org/WorldTree/pull/42",
            "title": record.title,
            "state": "closed",
            "merged": true
        })))
        .mount(&server)
        .await;

    let refreshed = ctrl.refresh_pr_statuses().await.unwrap();
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].status, ContributionStatus::Merged);
}

#[tokio::test]
async fn gitee_notice_oauth_code_and_auto_pr_mocked() {
    let server = MockServer::start().await;
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg_path = tmp.path().join("cfg.json");

    let mut ctrl = open_isolated_controller(&ws, &cfg_path);
    assert_eq!(ctrl.gitee_notice(), GITEE_NO_DEVICE_FLOW_NOTICE);
    ctrl.set_git_client_options(GitClientOptions {
        fork_poll_attempts: 2,
        fork_poll_interval: std::time::Duration::from_millis(10),
        request_timeout: std::time::Duration::from_secs(5),
    })
    .unwrap();

    ctrl.update_repo_config(RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "upstream-gitee".into(),
        repo: "WorldTree".into(),
        base_branch: "master".into(),
        concepts_dir: "concepts".into(),
        logic_dir: "logic".into(),
        oauth_client_id: "gitee_cid".into(),
        oauth_client_secret: "gitee_sec".into(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(format!("{}/api/v5", server.uri())),
        oauth_base_url: Some(server.uri()),
    })
    .unwrap();

    let auth_url = ctrl
        .gitee_authorize_url("http://127.0.0.1:9999/callback", "st_1")
        .unwrap();
    assert!(auth_url.contains("client_id=gitee_cid"));

    Mock::given(method("POST"))
        .and(path("/oauth/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "access_token": "gitee_tok_999"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v5/user"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "login": "bob_gitee"
        })))
        .mount(&server)
        .await;

    let identity = ctrl
        .exchange_gitee_code("auth_code_1", "http://127.0.0.1:9999/callback")
        .await
        .unwrap();
    assert_eq!(identity.username, "bob_gitee");

    // Claim a redlink & fill valid non-cyclic definition/boundary
    let claimed = ctrl.claim_redlink_and_focus("行动").unwrap();
    ctrl.update_concept_form(|b| {
        b.set_definition("物理实体跨越[[边界]]产生可观测[[变化]]的外部输出过程。");
        b.update_example(
            0,
            ExampleKind::Negative,
            "仅在脑海中想象而不产生外部变化".into(),
            "未跨越任何物理边界产生可观测状态变化".into(),
        );
    });
    ctrl.save_active_draft().unwrap();

    Mock::given(method("POST"))
        .and(path("/api/v5/repos/upstream-gitee/WorldTree/forks"))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "full_name": "bob_gitee/WorldTree"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v5/repos/bob_gitee/WorldTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "full_name": "bob_gitee/WorldTree"
        })))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/v5/repos/upstream-gitee/WorldTree/branches/master"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "commit": { "sha": "gitee_sha_master" }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/v5/repos/bob_gitee/WorldTree/branches"))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "name": "contrib/mock"
        })))
        .mount(&server)
        .await;

    let concept_path = format!("/api/v5/repos/bob_gitee/WorldTree/contents/concepts/{}.md", claimed.id);
    Mock::given(method("GET"))
        .and(path(concept_path.clone()))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path(concept_path))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "content": { "name": format!("{}.md", claimed.id) }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/v5/repos/upstream-gitee/WorldTree/pulls"))
        .respond_with(ResponseTemplate::new(201).set_body_json(serde_json::json!({
            "number": 7,
            "html_url": "https://gitee.com/upstream-gitee/WorldTree/pulls/7"
        })))
        .mount(&server)
        .await;

    let pr = ctrl.submit_contribution_pr().await.unwrap();
    assert_eq!(pr.platform, GitPlatform::Gitee);
    assert_eq!(pr.pr_number, Some(7));
}

#[test]
fn chinese_concept_and_logic_id_collision_avoidance() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);
    assert_eq!(ctrl.store.concepts().len(), 8);

    // 概念A and 概念B collide under worldtree_core::slugify_term (`term_197afe`)
    ctrl.new_concept("概念A");
    ctrl.update_concept_form(|b| {
        b.set_definition("第一个概念A的直白定义。");
        b.update_example(
            0,
            ExampleKind::Negative,
            "概念A反例".into(),
            "说明A边界".into(),
        );
    });
    ctrl.save_active_draft().unwrap();

    ctrl.new_concept("概念B");
    ctrl.update_concept_form(|b| {
        b.set_definition("第二个概念B的直白定义。");
        b.update_example(
            0,
            ExampleKind::Negative,
            "概念B反例".into(),
            "说明B边界".into(),
        );
    });
    ctrl.save_active_draft().unwrap();

    assert_eq!(ctrl.store.concepts().len(), 10);
    assert!(ctrl.store.concepts().iter().any(|c| c.title == "概念A"));
    assert!(ctrl.store.concepts().iter().any(|c| c.title == "概念B"));

    // Updating an existing saved card (original_id = Some) keeps its own ID and doesn't overwrite 概念B
    let a_id = ctrl
        .store
        .concepts()
        .iter()
        .find(|c| c.title == "概念A")
        .unwrap()
        .id
        .clone();
    ctrl.select_concept(&a_id);
    ctrl.update_concept_form(|b| {
        b.set_definition("概念A更新后的直白定义。");
    });
    ctrl.save_active_draft().unwrap();
    assert_eq!(ctrl.store.concepts().len(), 10);
    assert!(ctrl.store.concepts().iter().any(|c| c.title == "概念B"));

    // 概念1 and 概念2 collide (`term_197afd`); test creating 概念2 via rename on unsaved card
    ctrl.new_concept("概念1");
    ctrl.update_concept_form(|b| b.set_definition("概念1定义。"));
    ctrl.save_active_draft().unwrap();

    ctrl.new_concept("新概念词条");
    ctrl.update_concept_form(|b| {
        b.set_title("概念2");
        b.set_definition("概念2定义。");
    });
    ctrl.save_active_draft().unwrap();
    assert_eq!(ctrl.store.concepts().len(), 12);
    assert!(ctrl.store.concepts().iter().any(|c| c.title == "概念1"));
    assert!(ctrl.store.concepts().iter().any(|c| c.title == "概念2"));

    // Batch 测试引用0..11 (where 0..9 all share the same 6-hex prefix) must preserve all 12 cards
    for i in 0..12 {
        let title = format!("测试引用{i}");
        ctrl.new_concept(&title);
        ctrl.update_concept_form(|b| b.set_definition(format!("{title}的独立定义。")));
        ctrl.save_active_draft().unwrap();
    }
    assert_eq!(ctrl.store.concepts().len(), 24);
    for i in 0..12 {
        let title = format!("测试引用{i}");
        assert!(
            ctrl.store.concepts().iter().any(|c| c.title == title),
            "missing {title} after batch save"
        );
    }

    // LogicCard collision avoidance (逻辑A / 逻辑B collide on `logic_term_197afe`)
    let initial_logic = ctrl.store.logic_cards().len();
    ctrl.new_logic("逻辑A");
    ctrl.update_logic_form(|b| {
        b.set_premise("逻辑A前提");
        b.update_step(0, "步骤1".into());
        b.update_step(1, "步骤2".into());
        b.set_conclusion("逻辑A结论");
    });
    ctrl.save_active_draft().unwrap();

    ctrl.new_logic("逻辑B");
    ctrl.update_logic_form(|b| {
        b.set_premise("逻辑B前提");
        b.update_step(0, "步骤1".into());
        b.update_step(1, "步骤2".into());
        b.set_conclusion("逻辑B结论");
    });
    ctrl.save_active_draft().unwrap();

    assert_eq!(ctrl.store.logic_cards().len(), initial_logic + 2);
    assert!(ctrl.store.logic_cards().iter().any(|l| l.title == "逻辑A"));
    assert!(ctrl.store.logic_cards().iter().any(|l| l.title == "逻辑B"));
}

#[test]
fn focus_id_continuity_on_unsaved_concept_rename_form_and_markdown() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);

    // Form mode rename on newly created unsaved concept
    ctrl.new_concept("新概念词条");
    let expected_initial = slugify_term("新概念词条");
    assert_eq!(ctrl.focus_id.as_deref(), Some(expected_initial.as_str()));

    ctrl.update_concept_form(|b| b.set_title("元认知"));
    let expected_renamed = slugify_term("元认知");
    assert_eq!(ctrl.focus_id.as_deref(), Some(expected_renamed.as_str()));
    assert!(ctrl.preview_dag.nodes.contains_key(&expected_renamed));
    assert!(
        ctrl.graph_layout
            .nodes
            .iter()
            .any(|n| n.id == expected_renamed && n.is_focused),
        "expected graph layout focus to remain on renamed unsaved concept"
    );

    // Markdown mode ID update on newly created unsaved concept
    ctrl.new_concept("临时草稿概念");
    ctrl.set_editor_mode(EditorMode::Markdown);
    let md = "---\nid: custom_md_concept\ntitle: 自定义MD概念\nstatus: active\naliases: []\n---\n\n## 定义\n依赖[[知识]]的测试定义。\n";
    ctrl.update_editor_markdown(md).unwrap();
    assert_eq!(ctrl.focus_id.as_deref(), Some("custom_md_concept"));
    assert!(ctrl.preview_dag.nodes.contains_key("custom_md_concept"));
}

#[cfg(unix)]
#[test]
fn atomic_switch_workspace_on_readonly_config_dir() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new().unwrap();
    let ws1 = tmp.path().join("ws1");
    let ws2 = tmp.path().join("ws2");
    let cfg_dir = tmp.path().join("ro_cfg_dir");
    fs::create_dir_all(&cfg_dir).unwrap();
    let cfg_path = cfg_dir.join("cfg.json");

    let mut ctrl = open_isolated_controller(&ws1, &cfg_path);
    ctrl.select_concept("person");
    ctrl.update_concept_form(|b| b.set_definition("ws1 未保存改动"));
    let prev_focus = ctrl.focus_id.clone();

    fs::set_permissions(&cfg_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let err = ctrl.switch_workspace(&ws2).unwrap_err();
    fs::set_permissions(&cfg_dir, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(
        !err.to_string().is_empty(),
        "expected config save failure error"
    );
    assert_eq!(ctrl.store.root_dir(), ws1.as_path());
    assert_ne!(
        ctrl.config.workspace_dir.as_deref(),
        Some(ws2.as_path())
    );
    assert!(!ctrl.config.recent_workspaces.contains(&ws2));
    assert_eq!(ctrl.focus_id, prev_focus);
    match &ctrl.editor {
        EditorTarget::Concept(b) => assert_eq!(b.card.definition, "ws1 未保存改动"),
        _ => panic!("expected ws1 editor state to remain intact"),
    }
}

#[test]
fn bracket_autocomplete_pipe_alias_and_sync_helpers() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);
    ctrl.select_concept("person");

    let sample = "通过[[知识|别名";
    let (trig, items) = ctrl
        .bracket_suggestions(sample, sample.len())
        .expect("should trigger on [[term|alias");
    assert_eq!(trig.query, "知识|别名");
    assert!(
        items.iter().any(|i| i.term == "知识"),
        "expected [[知识|别名]] to match 知识, got: {items:?}"
    );

    // Also matches red-links with |display suffix
    let red_items = query_bracket_suggestions(
        ctrl.store.concepts(),
        &ctrl.preview_dag,
        Some("person"),
        "行动|外部动作",
    );
    assert!(red_items.iter().any(|i| i.term == "行动"));

    assert!(!should_sync_text("相同文本", "相同文本"));
    assert!(should_sync_text("旧文本", "新文本"));

    assert_eq!(
        disambiguate_id("term_197afe", ["term_197afe", "term_197afe_2"], None),
        "term_197afe_3"
    );
    assert_eq!(
        disambiguate_id("term_197afe", ["term_197afe"], Some("term_197afe")),
        "term_197afe"
    );
}

#[test]
fn t5_desktop_rejects_markdown_id_path_traversal_and_sync_traversal() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("ws");
    let cfg = tmp.path().join("cfg.json");
    let mut ctrl = open_isolated_controller(&ws, &cfg);
    ctrl.select_concept("knowledge");

    let bad_md = "---\nid: ../../desktop_escape\ntitle: 桌面越界\nstatus: active\n---\n\n## 直白定义\n测试。\n\n## 边界与反例\n- [反例] 空 | 原因：缺条件\n";
    let md_err = ctrl
        .update_editor_markdown(bad_md)
        .expect_err("markdown id traversal must be rejected");
    assert!(
        md_err.contains("非法") || md_err.contains("跳转"),
        "expected Chinese path-safety error, got: {md_err}"
    );
    let save_err = ctrl
        .save_active_draft()
        .expect_err("save_active_draft must refuse traversal card");
    assert!(!save_err.to_string().is_empty());
    assert!(!tmp.path().join("desktop_escape.md").exists());

    let sync_err = ctrl
        .store
        .apply_synced_snapshot(
            worldtree_core::SyncedCorpusSnapshot {
                platform: GitPlatform::GitHub,
                repo_full_name: "org/repo".into(),
                base_branch: "main".into(),
                head_sha: None,
                synced_at: "2026-12-21T00:00:00Z".into(),
                concepts: vec![worldtree_core::SyncedCardFile {
                    id: "bad_sync".into(),
                    path: "concepts/bad_sync.md".into(),
                    content: "---\nid: ../../sync_escape\ntitle: 远端越界\nstatus: active\n---\n\n## 直白定义\n测试。\n".into(),
                }],
                logic: vec![],
            },
            false,
        )
        .expect_err("sync traversal must be rejected");
    assert!(!sync_err.to_string().is_empty());
    assert!(!tmp.path().join("sync_escape.md").exists());
}

#[test]
fn t5_desktop_windows_open_url_quoting_and_scheme_validation() {
    assert!(validate_http_browser_url("javascript:alert(1)").is_err());
    assert!(validate_http_browser_url("file:///etc/passwd").is_err());
    assert!(validate_http_browser_url("https://example.com/a\"b").is_err());
    assert!(build_open_browser_command_for_os("javascript:alert(1)", "windows").is_err());

    let oauth_url = "https://gitee.com/oauth/authorize?client_id=a&state=b";
    let win_cmd = build_open_browser_command_for_os(oauth_url, "windows")
        .expect("valid https url must produce Windows command");
    assert_eq!(win_cmd.program, "rundll32");
    assert_eq!(
        win_cmd.args,
        vec![
            "url.dll,FileProtocolHandler".to_string(),
            oauth_url.to_string()
        ]
    );

    let linux_cmd = build_open_browser_command_for_os(oauth_url, "linux")
        .expect("valid https url must produce Linux command");
    assert_eq!(linux_cmd.program, "xdg-open");
    assert_eq!(linux_cmd.args, vec![oauth_url.to_string()]);
}
