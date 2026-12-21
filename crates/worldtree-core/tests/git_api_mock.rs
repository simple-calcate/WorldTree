use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::tempdir;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};
use worldtree_core::{
    CardType, ConceptCard, ConceptStatus, ContributionStatus, DeviceTokenPoll, DraftAction,
    DraftChange, GitClientOptions, GitHostClient, GitPlatform, RepoConfig, WorkspaceStore,
    build_dag_report, serialize_concept_markdown, validate_corpus,
};

#[derive(Default)]
struct MockHostState {
    poll_count: usize,
    fork_created: bool,
    fork_poll_hits: usize,
    fail_delete_for_gitee: bool,
    recorded_requests: Vec<(String, String, Option<Value>)>,
    pr_status: String,
}

fn fast_client() -> GitHostClient {
    GitHostClient::with_options(GitClientOptions {
        fork_poll_attempts: 5,
        fork_poll_interval: Duration::from_millis(5),
        request_timeout: Duration::from_secs(5),
    })
    .unwrap()
}

struct GitHubDispatcher {
    state: Arc<Mutex<MockHostState>>,
    base_url: String,
    seed_knowledge_md: String,
    seed_logic_md: String,
}

impl Respond for GitHubDispatcher {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let method = req.method.as_str().to_string();
        let path = req.url.path().to_string();
        let query = req.url.query().unwrap_or("").to_string();
        let body_json: Option<Value> = serde_json::from_slice(&req.body).ok();

        let mut st = self.state.lock().unwrap();
        st.recorded_requests
            .push((method.clone(), format!("{path}?{query}"), body_json.clone()));

        if method == "POST" && path == "/login/device/code" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "device_code": "dev_code_123",
                "user_code": "ABCD-1234",
                "verification_uri": "https://github.com/login/device",
                "expires_in": 900,
                "interval": 5
            }));
        }

        if method == "POST" && path == "/login/oauth/access_token" {
            st.poll_count += 1;
            return match st.poll_count {
                1 => ResponseTemplate::new(200).set_body_json(json!({
                    "error": "authorization_pending"
                })),
                2 => ResponseTemplate::new(200).set_body_json(json!({
                    "error": "slow_down",
                    "interval": 10
                })),
                _ => ResponseTemplate::new(200).set_body_json(json!({
                    "access_token": "gho_mock_token_xyz",
                    "token_type": "bearer"
                })),
            };
        }

        if method == "GET" && path == "/user" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "login": "alice_contrib"
            }));
        }

        // Sync upstream corpus
        if method == "GET" && path == "/repos/upstream/worldtree/contents/concepts" {
            return ResponseTemplate::new(200).set_body_json(json!([
                {
                    "type": "file",
                    "name": "knowledge.md",
                    "path": "concepts/knowledge.md",
                    "download_url": format!("{}/raw/knowledge.md", self.base_url)
                }
            ]));
        }
        if method == "GET" && path == "/raw/knowledge.md" {
            return ResponseTemplate::new(200).set_body_string(&self.seed_knowledge_md);
        }
        if method == "GET" && path == "/repos/upstream/worldtree/contents/logic" {
            return ResponseTemplate::new(200).set_body_json(json!([
                {
                    "type": "file",
                    "name": "logic_knowledge_desert.md",
                    "path": "logic/logic_knowledge_desert.md",
                    "url": format!("{}/blobs/logic_knowledge_desert", self.base_url)
                }
            ]));
        }
        if method == "GET" && path == "/blobs/logic_knowledge_desert" {
            let b64 = BASE64_STANDARD.encode(self.seed_logic_md.as_bytes());
            return ResponseTemplate::new(200).set_body_json(json!({
                "content": format!("{b64}\n"),
                "encoding": "base64"
            }));
        }

        // Fork check & creation
        if method == "GET" && path == "/repos/alice_contrib/worldtree" {
            if !st.fork_created {
                return ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"}));
            }
            st.fork_poll_hits += 1;
            if st.fork_poll_hits == 1 {
                return ResponseTemplate::new(404).set_body_json(json!({"message": "Initializing"}));
            }
            return ResponseTemplate::new(200).set_body_json(json!({"full_name": "alice_contrib/worldtree"}));
        }
        if method == "POST" && path == "/repos/upstream/worldtree/forks" {
            st.fork_created = true;
            return ResponseTemplate::new(202).set_body_json(json!({"full_name": "alice_contrib/worldtree"}));
        }

        // Branch ref lookup & creation
        if method == "GET" && (path == "/repos/upstream/worldtree/git/ref/heads/main" || path == "/repos/alice_contrib/worldtree/git/ref/heads/main") {
            return ResponseTemplate::new(200).set_body_json(json!({
                "object": { "sha": "sha_main_123456" }
            }));
        }
        if method == "POST" && path == "/repos/alice_contrib/worldtree/git/refs" {
            return ResponseTemplate::new(201).set_body_json(json!({"ref": "refs/heads/contrib/test"}));
        }

        // File existence check on branch
        if method == "GET" && path == "/repos/alice_contrib/worldtree/contents/concepts/new_concept.md" {
            return ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"}));
        }
        if method == "GET" && path == "/repos/alice_contrib/worldtree/contents/concepts/knowledge.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"sha": "sha_existing_knowledge"}));
        }
        if method == "GET" && path == "/repos/alice_contrib/worldtree/contents/concepts/old_concept.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"sha": "sha_existing_old"}));
        }

        // File writes & deletes
        if method == "PUT" && path.starts_with("/repos/alice_contrib/worldtree/contents/") {
            return ResponseTemplate::new(200).set_body_json(json!({"commit": {"sha": "commit_sha"}}));
        }
        if method == "DELETE" && path == "/repos/alice_contrib/worldtree/contents/concepts/old_concept.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"commit": {"sha": "del_sha"}}));
        }

        // Pulls
        if method == "POST" && path == "/repos/upstream/worldtree/pulls" {
            return ResponseTemplate::new(201).set_body_json(json!({
                "number": 42,
                "html_url": "https://github.com/upstream/worldtree/pull/42"
            }));
        }
        if method == "GET" && path == "/repos/upstream/worldtree/pulls/42" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "number": 42,
                "state": "closed",
                "merged": true,
                "merged_at": "2026-12-01T12:10:00Z",
                "html_url": "https://github.com/upstream/worldtree/pull/42",
                "title": "corpus: test",
                "head": { "ref": "contrib/test" }
            }));
        }

        ResponseTemplate::new(404).set_body_json(json!({"message": format!("unhandled {method} {path}")}))
    }
}

struct GiteeDispatcher {
    state: Arc<Mutex<MockHostState>>,
}

impl Respond for GiteeDispatcher {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let method = req.method.as_str().to_string();
        let path = req.url.path().to_string();
        let query = req.url.query().unwrap_or("").to_string();
        let body_json: Option<Value> = serde_json::from_slice(&req.body).ok();

        let mut st = self.state.lock().unwrap();
        st.recorded_requests
            .push((method.clone(), format!("{path}?{query}"), body_json.clone()));

        if method == "POST" && path == "/oauth/token" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "gitee_tok_999"
            }));
        }

        if method == "GET" && path == "/api/v5/user" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "login": "bob_gitee"
            }));
        }

        if method == "GET" && path == "/api/v5/repos/bob_gitee/worldtree" {
            if !st.fork_created {
                return ResponseTemplate::new(404).set_body_json(json!({"message": "404 Not Found"}));
            }
            return ResponseTemplate::new(200).set_body_json(json!({"full_name": "bob_gitee/worldtree"}));
        }

        if method == "POST" && path == "/api/v5/repos/upstream/worldtree/forks" {
            st.fork_created = true;
            return ResponseTemplate::new(201).set_body_json(json!({"full_name": "bob_gitee/worldtree"}));
        }

        if method == "GET" && path == "/api/v5/repos/upstream/worldtree/branches/main" {
            return ResponseTemplate::new(200).set_body_json(json!({
                "commit": { "sha": "gitee_upstream_sha_777" }
            }));
        }

        if method == "POST" && path == "/api/v5/repos/bob_gitee/worldtree/branches" {
            return ResponseTemplate::new(201).set_body_json(json!({"name": "contrib/branch"}));
        }

        if method == "GET" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/added_gitee.md" {
            return ResponseTemplate::new(404).set_body_json(json!({"message": "Not Found"}));
        }
        if method == "GET" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/modified_gitee.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"sha": "gitee_mod_sha"}));
        }
        if method == "GET" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/deleted_gitee.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"sha": "gitee_del_sha"}));
        }

        if method == "POST" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/added_gitee.md" {
            return ResponseTemplate::new(201).set_body_json(json!({"content": {"sha": "new_sha"}}));
        }
        if method == "PUT" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/modified_gitee.md" {
            return ResponseTemplate::new(200).set_body_json(json!({"content": {"sha": "upd_sha"}}));
        }
        if method == "DELETE" && path == "/api/v5/repos/bob_gitee/worldtree/contents/concepts/deleted_gitee.md" {
            if st.fail_delete_for_gitee {
                return ResponseTemplate::new(422).set_body_json(json!({"message": "cannot delete protected file"}));
            }
            return ResponseTemplate::new(200).set_body_json(json!({"commit": {"sha": "del_sha"}}));
        }

        if method == "POST" && path == "/api/v5/repos/upstream/worldtree/pulls" {
            return ResponseTemplate::new(201).set_body_json(json!({
                "number": 88,
                "html_url": "https://gitee.com/upstream/worldtree/pulls/88"
            }));
        }

        if method == "GET" && path == "/api/v5/repos/upstream/worldtree/pulls/88" {
            let state_str = if st.pr_status.is_empty() {
                "merged"
            } else {
                st.pr_status.as_str()
            };
            return ResponseTemplate::new(200).set_body_json(json!({
                "number": 88,
                "state": state_str,
                "html_url": "https://gitee.com/upstream/worldtree/pulls/88",
                "title": "corpus: gitee pr",
                "head": { "label": "bob_gitee:contrib/test" }
            }));
        }

        ResponseTemplate::new(404).set_body_json(json!({"message": format!("unhandled {method} {path}")}))
    }
}

#[tokio::test]
async fn github_device_flow_pending_slow_down_then_authorized() {
    let server = MockServer::start().await;
    let state = Arc::new(Mutex::new(MockHostState::default()));
    Mock::given(any())
        .respond_with(GitHubDispatcher {
            state: state.clone(),
            base_url: server.uri(),
            seed_knowledge_md: String::new(),
            seed_logic_md: String::new(),
        })
        .mount(&server)
        .await;

    let client = fast_client();
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        oauth_client_id: "Iv1.testclient".into(),
        api_base_url: Some(server.uri()),
        oauth_base_url: Some(server.uri()),
        ..Default::default()
    };

    let dev = client.request_github_device_code(&cfg).await.unwrap();
    assert_eq!(dev.user_code, "ABCD-1234");
    assert_eq!(dev.device_code, "dev_code_123");

    let p1 = client
        .poll_github_device_token(&cfg, &dev.device_code)
        .await
        .unwrap();
    assert_eq!(
        p1,
        DeviceTokenPoll::Pending {
            slow_down: false,
            suggested_interval_secs: 5
        }
    );

    let p2 = client
        .poll_github_device_token(&cfg, &dev.device_code)
        .await
        .unwrap();
    assert_eq!(
        p2,
        DeviceTokenPoll::Pending {
            slow_down: true,
            suggested_interval_secs: 10
        }
    );

    let p3 = client
        .poll_github_device_token(&cfg, &dev.device_code)
        .await
        .unwrap();
    assert_eq!(
        p3,
        DeviceTokenPoll::Authorized {
            access_token: "gho_mock_token_xyz".into(),
            username: "alice_contrib".into(),
        }
    );
}

#[tokio::test]
async fn github_sync_and_full_auto_pr_pipeline() {
    let server = MockServer::start().await;
    let state = Arc::new(Mutex::new(MockHostState::default()));

    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path(), None).unwrap();
    let seed_knowledge_md =
        std::fs::read_to_string(dir.path().join("concepts/knowledge.md")).unwrap();
    let seed_logic_md =
        std::fs::read_to_string(dir.path().join("logic/logic_knowledge_desert.md")).unwrap();

    Mock::given(any())
        .respond_with(GitHubDispatcher {
            state: state.clone(),
            base_url: server.uri(),
            seed_knowledge_md,
            seed_logic_md,
        })
        .mount(&server)
        .await;

    let client = fast_client();
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "upstream".into(),
        repo: "worldtree".into(),
        base_branch: "main".into(),
        concepts_dir: "concepts".into(),
        logic_dir: "logic".into(),
        token: "gho_mock_token_xyz".into(),
        api_base_url: Some(server.uri()),
        oauth_base_url: Some(server.uri()),
        ..Default::default()
    };

    // Dirty local edit before sync
    let mut dirty_concept = store
        .concepts()
        .iter()
        .find(|c| c.id == "knowledge")
        .unwrap()
        .clone();
    dirty_concept.definition = "本地尚未提交的 [[人]] 与 [[新红链词]] 定义。".into();
    store
        .save_concept(Some("knowledge"), dirty_concept)
        .unwrap();

    // Sync upstream (should preserve dirty knowledge!)
    let snapshot = client.sync_upstream_corpus(&cfg).await.unwrap();
    assert_eq!(snapshot.concepts.len(), 1);
    assert_eq!(snapshot.logic.len(), 1);
    let outcome = store.apply_synced_snapshot(snapshot, false).unwrap();
    assert!(outcome.preserved_dirty_ids.contains(&"knowledge".to_string()));

    // Prepare Added, Modified, Deleted changes
    let new_card = ConceptCard {
        id: "new_concept".into(),
        title: "新概念".into(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: "依赖 [[新红链词]] 的新概念。".into(),
        anchor_criterion: String::new(),
        examples: vec![worldtree_core::BoundaryExample {
            id: "ex".into(),
            kind: worldtree_core::ExampleKind::Negative,
            content: "反例".into(),
            reason: "原因".into(),
        }],
        dialogues: vec![],
        raw_markdown: None,
    };
    let new_md = serialize_concept_markdown(&new_card);
    let mod_md = store
        .concepts()
        .iter()
        .find(|c| c.id == "knowledge")
        .map(serialize_concept_markdown)
        .unwrap();

    let all_concepts = vec![
        store
            .concepts()
            .iter()
            .find(|c| c.id == "knowledge")
            .unwrap()
            .clone(),
        new_card,
    ];
    let dag = build_dag_report(&all_concepts, &[]);
    let validation = validate_corpus(&all_concepts, &[], &dag);
    assert!(validation.can_submit);

    let changes = vec![
        DraftChange {
            path: "concepts/new_concept.md".into(),
            card_type: CardType::Concept,
            card_id: "new_concept".into(),
            title: "新概念".into(),
            action: DraftAction::Added,
            before_content: String::new(),
            after_content: new_md,
        },
        DraftChange {
            path: "concepts/knowledge.md".into(),
            card_type: CardType::Concept,
            card_id: "knowledge".into(),
            title: "知识".into(),
            action: DraftAction::Modified,
            before_content: "old".into(),
            after_content: mod_md,
        },
        DraftChange {
            path: "concepts/old_concept.md".into(),
            card_type: CardType::Concept,
            card_id: "old_concept".into(),
            title: "旧概念".into(),
            action: DraftAction::Deleted,
            before_content: "old".into(),
            after_content: String::new(),
        },
    ];

    let mut progress_snapshots = Vec::new();
    let record = client
        .submit_contribution_pr(&cfg, &cfg.token, &changes, &dag, &validation, |steps| {
            progress_snapshots.push(steps.to_vec());
        })
        .await
        .expect("GitHub PR pipeline should succeed");

    assert_eq!(record.pr_number, Some(42));
    assert!(record.pr_url.ends_with("/pull/42"));
    assert!(!progress_snapshots.is_empty());

    // Inspect recorded HTTP requests
    let st = state.lock().unwrap();
    assert!(st.fork_poll_hits >= 2);
    let put_new = st
        .recorded_requests
        .iter()
        .find(|(m, p, _)| m == "PUT" && p.starts_with("/repos/alice_contrib/worldtree/contents/concepts/new_concept.md"))
        .unwrap();
    assert!(put_new.2.as_ref().unwrap().get("sha").is_none());

    let put_mod = st
        .recorded_requests
        .iter()
        .find(|(m, p, _)| m == "PUT" && p.starts_with("/repos/alice_contrib/worldtree/contents/concepts/knowledge.md"))
        .unwrap();
    assert_eq!(
        put_mod.2.as_ref().unwrap()["sha"].as_str(),
        Some("sha_existing_knowledge")
    );

    let post_pr = st
        .recorded_requests
        .iter()
        .find(|(m, p, _)| m == "POST" && p.starts_with("/repos/upstream/worldtree/pulls"))
        .unwrap();
    let pr_body = post_pr.2.as_ref().unwrap()["body"].as_str().unwrap();
    assert!(pr_body.contains("新概念"));
    assert!(pr_body.contains("[[新红链词]]"));
    assert!(pr_body.contains("0 条闭环"));
    drop(st);

    let refreshed = client.fetch_pr_status(&cfg, &cfg.token, 42).await.unwrap();
    assert_eq!(refreshed.status, ContributionStatus::Merged);
}

#[tokio::test]
async fn gitee_oauth_code_and_full_auto_pr_fixes_post_branch() {
    let server = MockServer::start().await;
    let state = Arc::new(Mutex::new(MockHostState::default()));
    Mock::given(any())
        .respond_with(GiteeDispatcher {
            state: state.clone(),
        })
        .mount(&server)
        .await;

    let client = fast_client();
    let cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "upstream".into(),
        repo: "worldtree".into(),
        base_branch: "main".into(),
        concepts_dir: "concepts".into(),
        logic_dir: "logic".into(),
        oauth_client_id: "gitee_cid".into(),
        oauth_client_secret: "gitee_csec".into(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(format!("{}/api/v5", server.uri())),
        oauth_base_url: Some(server.uri()),
    };

    // Test OAuth authorize URL + loopback listener + token exchange
    let (listener, redirect_uri) = GitHostClient::bind_oauth_loopback_listener().await.unwrap();
    let auth_url = GitHostClient::gitee_oauth_authorize_url(&cfg, &redirect_uri, "st123").unwrap();
    assert!(auth_url.contains("/oauth/authorize?"));
    assert!(auth_url.contains("state=st123"));

    let callback_target = format!("{redirect_uri}?code=auth_code_555&state=st123");
    let browser_sim = tokio::spawn(async move {
        let _ = reqwest::Client::new().get(&callback_target).send().await;
    });
    let code = GitHostClient::await_oauth_loopback_code(listener, "st123", Duration::from_secs(3))
        .await
        .unwrap();
    browser_sim.await.unwrap();
    assert_eq!(code, "auth_code_555");

    let ident = client
        .exchange_gitee_oauth_code(&cfg, &code, &redirect_uri)
        .await
        .unwrap();
    assert_eq!(ident.access_token, "gitee_tok_999");
    assert_eq!(ident.username, "bob_gitee");

    let c1 = ConceptCard {
        id: "added_gitee".into(),
        title: "Gitee新增".into(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: "包含 [[待认领红链]]。".into(),
        anchor_criterion: String::new(),
        examples: vec![worldtree_core::BoundaryExample {
            id: "ex1".into(),
            kind: worldtree_core::ExampleKind::Negative,
            content: "反例".into(),
            reason: "原因".into(),
        }],
        dialogues: vec![],
        raw_markdown: None,
    };
    let dag = build_dag_report(&[c1.clone()], &[]);
    let validation = validate_corpus(&[c1.clone()], &[], &dag);

    let changes = vec![
        DraftChange {
            path: "concepts/added_gitee.md".into(),
            card_type: CardType::Concept,
            card_id: "added_gitee".into(),
            title: "Gitee新增".into(),
            action: DraftAction::Added,
            before_content: String::new(),
            after_content: serialize_concept_markdown(&c1),
        },
        DraftChange {
            path: "concepts/modified_gitee.md".into(),
            card_type: CardType::Concept,
            card_id: "modified_gitee".into(),
            title: "Gitee修改".into(),
            action: DraftAction::Modified,
            before_content: "old".into(),
            after_content: "new".into(),
        },
        DraftChange {
            path: "concepts/deleted_gitee.md".into(),
            card_type: CardType::Concept,
            card_id: "deleted_gitee".into(),
            title: "Gitee删除".into(),
            action: DraftAction::Deleted,
            before_content: "old".into(),
            after_content: String::new(),
        },
    ];

    let record = client
        .submit_contribution_pr(&cfg, &ident.access_token, &changes, &dag, &validation, |_| {})
        .await
        .expect("Gitee PR pipeline should succeed");
    assert_eq!(record.pr_number, Some(88));
    assert!(record.branch_name.starts_with("contrib/"));

    // Regression guard: verify POST /contents includes "branch"
    {
        let st = state.lock().unwrap();
        let branch_req = st
            .recorded_requests
            .iter()
            .find(|(m, p, _)| m == "POST" && p.starts_with("/api/v5/repos/bob_gitee/worldtree/branches"))
            .unwrap();
        let b_json = branch_req.2.as_ref().unwrap();
        assert_eq!(b_json["branch_name"].as_str(), Some(record.branch_name.as_str()));
        assert_eq!(b_json["refs"].as_str(), Some("gitee_upstream_sha_777"));

        let post_added = st
            .recorded_requests
            .iter()
            .find(|(m, p, _)| m == "POST" && p.starts_with("/api/v5/repos/bob_gitee/worldtree/contents/concepts/added_gitee.md"))
            .unwrap();
        assert_eq!(
            post_added.2.as_ref().unwrap()["branch"].as_str(),
            Some(record.branch_name.as_str()),
            "Gitee POST /contents MUST include branch field"
        );

        let put_mod = st
            .recorded_requests
            .iter()
            .find(|(m, p, _)| m == "PUT" && p.starts_with("/api/v5/repos/bob_gitee/worldtree/contents/concepts/modified_gitee.md"))
            .unwrap();
        assert_eq!(put_mod.2.as_ref().unwrap()["sha"].as_str(), Some("gitee_mod_sha"));
        assert_eq!(
            put_mod.2.as_ref().unwrap()["branch"].as_str(),
            Some(record.branch_name.as_str())
        );
    }

    let pr_status = client
        .fetch_pr_status(&cfg, &ident.access_token, 88)
        .await
        .unwrap();
    assert_eq!(pr_status.status, ContributionStatus::Merged);

    // Negative test: Gitee DELETE error MUST NOT be silently ignored
    state.lock().unwrap().fail_delete_for_gitee = true;
    let err = client
        .submit_contribution_pr(
            &cfg,
            &ident.access_token,
            &[changes[2].clone()],
            &dag,
            &validation,
            |_| {},
        )
        .await
        .expect_err("Gitee DELETE 422 must fail loudly");
    assert!(err.to_string().contains("Gitee 校验未通过"));
}

#[tokio::test]
async fn chinese_error_localization_and_draft_preservation() {
    let dir = tempdir().unwrap();
    let mut store = WorkspaceStore::open(dir.path(), None).unwrap();
    let mut c = store.concepts()[0].clone();
    c.definition = "草稿保留验证定义。".into();
    store.save_concept(Some(&c.id.clone()), c).unwrap();
    let expected_changes = store.compute_draft_changes();
    assert_eq!(expected_changes.len(), 1);

    let dag = store.dag_report();
    let val = store.validation_report();
    let client = fast_client();

    let status_map: HashMap<u16, &str> = HashMap::from([
        (401, "授权已失效或令牌无效"),
        (403, "权限不足"),
        (404, "未找到目标仓库"),
        (422, "校验未通过"),
    ]);

    for (code, expected_substr) in status_map {
        let server = MockServer::start().await;
        Mock::given(any())
            .respond_with(
                ResponseTemplate::new(code).set_body_json(json!({"message": "mock failure"})),
            )
            .mount(&server)
            .await;

        let cfg = RepoConfig {
            platform: GitPlatform::GitHub,
            owner: "upstream".into(),
            repo: "worldtree".into(),
            base_branch: "main".into(),
            token: "tok".into(),
            api_base_url: Some(server.uri()),
            oauth_base_url: Some(server.uri()),
            ..Default::default()
        };

        let err = client
            .submit_contribution_pr(&cfg, "tok", &expected_changes, &dag, &val, |_| {})
            .await
            .expect_err("must return localized Chinese error");
        let msg = err.to_string();
        assert!(
            msg.contains(expected_substr),
            "HTTP {code} message '{msg}' should contain '{expected_substr}'"
        );
    }

    // Also verify expired_token Chinese message
    let server = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"error": "expired_token"})))
        .mount(&server)
        .await;
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        oauth_client_id: "cid".into(),
        api_base_url: Some(server.uri()),
        oauth_base_url: Some(server.uri()),
        ..Default::default()
    };
    let err = client
        .poll_github_device_token(&cfg, "dev1")
        .await
        .expect_err("expired_token must return Chinese error");
    assert!(err.to_string().contains("已过期"));

    // Verify local WorkspaceStore drafts remain completely intact
    assert_eq!(store.compute_draft_changes(), expected_changes);
}

#[tokio::test]
async fn t5_git_api_network_error_redacts_gitee_access_token_and_preserves_slash_branch() {
    // (a) Closed loopback port with Gitee token must redact raw PAT from error string
    let unused_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_port = unused_listener.local_addr().unwrap().port();
    drop(unused_listener);

    let client = fast_client();
    let secret = "SECRET_PAT_987654";
    let gitee_cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "org".into(),
        repo: "worldtree".into(),
        base_branch: "master".into(),
        token: secret.into(),
        api_base_url: Some(format!("http://127.0.0.1:{closed_port}/api/v5")),
        oauth_base_url: Some(format!("http://127.0.0.1:{closed_port}")),
        ..Default::default()
    };

    let err_pr = client
        .fetch_pr_status(&gitee_cfg, secret, 1)
        .await
        .expect_err("closed port must error");
    assert!(
        !err_pr.to_string().contains(secret),
        "Gitee fetch_pr_status error leaked PAT: {err_pr}"
    );
    assert!(err_pr.to_string().contains("网络请求异常"));

    let err_sync = client
        .sync_upstream_corpus(&gitee_cfg)
        .await
        .expect_err("closed port sync must error");
    assert!(
        !err_sync.to_string().contains(secret),
        "Gitee sync_upstream_corpus error leaked PAT: {err_sync}"
    );

    // (b) GitHub slash-containing base_branch ("release/2026") hits unencoded slash ref path
    let server = MockServer::start().await;
    let recorded_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let paths_ref = recorded_paths.clone();
    let tmp = tempdir().unwrap();
    let store = WorkspaceStore::open(tmp.path(), None).unwrap();
    let seed_knowledge_md = serialize_concept_markdown(
        store.concepts().iter().find(|c| c.id == "knowledge").unwrap(),
    );

    struct SlashBranchDispatcher {
        paths: Arc<Mutex<Vec<String>>>,
        base_url: String,
        seed_knowledge_md: String,
    }
    impl Respond for SlashBranchDispatcher {
        fn respond(&self, req: &Request) -> ResponseTemplate {
            let p = req.url.path().to_string();
            let method = req.method.as_str();
            self.paths.lock().unwrap().push(format!("{method} {p}"));
            if method == "GET" && p == "/user" {
                return ResponseTemplate::new(200).set_body_json(json!({"login": "upstream"}));
            }
            if method == "GET" && p == "/repos/upstream/worldtree/contents/concepts" {
                return ResponseTemplate::new(200).set_body_json(json!([{
                    "type": "file",
                    "name": "knowledge.md",
                    "path": "concepts/knowledge.md",
                    "download_url": format!("{}/raw/knowledge.md", self.base_url)
                }]));
            }
            if method == "GET" && p == "/raw/knowledge.md" {
                return ResponseTemplate::new(200).set_body_string(&self.seed_knowledge_md);
            }
            if method == "GET" && p == "/repos/upstream/worldtree/contents/logic" {
                return ResponseTemplate::new(404);
            }
            if method == "GET" && p == "/repos/upstream/worldtree/git/ref/heads/release/2026" {
                return ResponseTemplate::new(200)
                    .set_body_json(json!({"object": {"sha": "sha_release_2026"}}));
            }
            if method == "POST" && p == "/repos/upstream/worldtree/git/refs" {
                return ResponseTemplate::new(201).set_body_json(json!({"ref": "refs/heads/contrib/x"}));
            }
            if method == "GET" && p.starts_with("/repos/upstream/worldtree/contents/concepts/") {
                return ResponseTemplate::new(404);
            }
            if method == "PUT" && p.starts_with("/repos/upstream/worldtree/contents/concepts/") {
                return ResponseTemplate::new(201).set_body_json(json!({"content": {"sha": "s1"}}));
            }
            if method == "POST" && p == "/repos/upstream/worldtree/pulls" {
                return ResponseTemplate::new(201)
                    .set_body_json(json!({"number": 77, "html_url": "https://github.com/upstream/worldtree/pull/77"}));
            }
            ResponseTemplate::new(404).set_body_json(json!({"message": format!("unhandled {method} {p}")}))
        }
    }

    Mock::given(any())
        .respond_with(SlashBranchDispatcher {
            paths: paths_ref,
            base_url: server.uri(),
            seed_knowledge_md,
        })
        .mount(&server)
        .await;

    let gh_cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "upstream".into(),
        repo: "worldtree".into(),
        base_branch: "release/2026".into(),
        token: "gho_tok".into(),
        api_base_url: Some(server.uri()),
        oauth_base_url: Some(server.uri()),
        ..Default::default()
    };

    let synced = client.sync_upstream_corpus(&gh_cfg).await.expect("sync slash branch");
    assert_eq!(synced.head_sha.as_deref(), Some("sha_release_2026"));

    let dag = build_dag_report(store.concepts(), store.logic_cards());
    let val = validate_corpus(store.concepts(), store.logic_cards(), &dag);
    let change = DraftChange {
        path: "concepts/knowledge.md".into(),
        card_type: CardType::Concept,
        card_id: "knowledge".into(),
        title: "知识".into(),
        action: DraftAction::Modified,
        before_content: String::new(),
        after_content: "updated".into(),
    };
    let pr = client
        .submit_contribution_pr(&gh_cfg, "gho_tok", &[change], &dag, &val, |_| {})
        .await
        .expect("submit PR against release/2026");
    assert_eq!(pr.pr_number, Some(77));

    let seen = recorded_paths.lock().unwrap();
    assert!(
        seen.iter()
            .any(|s| s == "GET /repos/upstream/worldtree/git/ref/heads/release/2026"),
        "expected unencoded slash ref path, got: {seen:?}"
    );
    assert!(
        !seen.iter().any(|s| s.contains("release%2F2026")),
        "must not %2F-encode slash in git/ref/heads path: {seen:?}"
    );
}
