use serde_json::json;
use worldtree_core::dag::build_dag_report;
use worldtree_core::git_api::{DeviceTokenPoll, GitHostClient};
use worldtree_core::models::{
    CardType, ContributionStatus, DraftAction, DraftChange, GitPlatform, RepoConfig,
    SubmitProgressStep,
};
use worldtree_core::seed::load_embedded_seed_corpus;
use worldtree_core::validator::validate_corpus;
use worldtree_e2e::{start_stateful_mock_server, MockGitScenario};

fn github_config(base_url: &str) -> RepoConfig {
    RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".to_string(),
        repo: "WorldTree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "mock_gh_client".to_string(),
        oauth_client_secret: String::new(),
        token: "gho_mock_token_123".to_string(),
        username: "mock-contributor".to_string(),
        api_base_url: Some(base_url.to_string()),
        oauth_base_url: Some(base_url.to_string()),
    }
}

fn gitee_config(base_url: &str) -> RepoConfig {
    RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "simple-calcate".to_string(),
        repo: "WorldTree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "mock_gitee_client".to_string(),
        oauth_client_secret: "mock_gitee_secret".to_string(),
        token: "gitee_pat_mock_123".to_string(),
        username: "mock-contributor".to_string(),
        api_base_url: Some(format!("{base_url}/api/v5")),
        oauth_base_url: Some(base_url.to_string()),
    }
}

#[tokio::test]
async fn t1_f7_01_config_switches_github_and_gitee() {
    let gh = github_config("http://127.0.0.1:9999");
    let gt = gitee_config("http://127.0.0.1:8888");
    assert_eq!(gh.platform, GitPlatform::GitHub);
    assert_eq!(gt.platform, GitPlatform::Gitee);
    assert_ne!(gh.api_base_url, gt.api_base_url);

    let auth_url = GitHostClient::gitee_oauth_authorize_url(
        &gt,
        "http://127.0.0.1:19876/callback",
        "state123",
    )
    .expect("generate Gitee OAuth authorize URL");
    assert!(auth_url.contains("mock_gitee_client"));
    assert!(auth_url.contains("state123"));
}

#[tokio::test]
async fn t1_f7_02_github_device_flow_returns_code_and_token() {
    let mut scenario = MockGitScenario::default();
    scenario.device_token_sequence = vec![json!({
        "access_token": "gho_device_verified_999",
        "token_type": "bearer",
        "scope": "public_repo"
    })];
    let (server, _state) = start_stateful_mock_server(scenario);
    let cfg = github_config(&server.base_url());
    let client = GitHostClient::new().unwrap();

    let code_resp = client
        .request_github_device_code(&cfg)
        .await
        .expect("request GitHub device code");
    assert!(!code_resp.user_code.is_empty());
    assert!(code_resp.user_code.len() >= 8);
    assert!(!code_resp.device_code.is_empty());

    let poll = client
        .poll_github_device_token(&cfg, &code_resp.device_code)
        .await
        .expect("poll GitHub device token");
    match poll {
        DeviceTokenPoll::Authorized { access_token, .. } => {
            assert_eq!(access_token, "gho_device_verified_999");
        }
        other => panic!("expected DeviceTokenPoll::Authorized, got {other:?}"),
    }
}

#[tokio::test]
async fn t1_f7_03_github_full_pr_pipeline_with_dag_proof() {
    let scenario = MockGitScenario::default();
    let (server, state) = start_stateful_mock_server(scenario);
    let cfg = github_config(&server.base_url());
    let client = GitHostClient::new().unwrap();

    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let validation = validate_corpus(&concepts, &logic, &dag);

    let changes = vec![DraftChange {
        path: "concepts/perception.md".to_string(),
        card_type: CardType::Concept,
        card_id: "perception".to_string(),
        title: "感知".to_string(),
        action: DraftAction::Added,
        before_content: String::new(),
        after_content: "---\nid: perception\ntitle: 感知\nstatus: anchor\n---\n".to_string(),
    }];

    let mut steps: Vec<SubmitProgressStep> = Vec::new();
    let record = client
        .submit_contribution_pr(&cfg, &cfg.token, &changes, &dag, &validation, |snapshot| {
            steps = snapshot.to_vec();
        })
        .await
        .expect("GitHub PR submit should succeed");

    assert_eq!(record.platform, GitPlatform::GitHub);
    assert!(record.branch_name.starts_with("contrib/"));
    assert_eq!(record.pr_number, Some(42));
    assert!(!steps.is_empty());

    let st = state.lock().unwrap();
    assert!(!st.created_branches.is_empty());
    assert_eq!(st.committed_files.len(), 1);
    assert_eq!(st.created_prs.len(), 1);
    let pr_body = st.created_prs[0]["body"].as_str().unwrap_or("");
    assert!(
        pr_body.contains("DAG") || pr_body.contains("无环") || pr_body.contains("感知"),
        "PR body should include DAG check proof and changed card summary: {pr_body}"
    );
}

#[tokio::test]
async fn t1_f7_04_gitee_full_pr_pipeline_branch_and_contents() {
    let mut scenario = MockGitScenario::default();
    scenario.existing_files.insert(
        "concepts/knowledge.md".to_string(),
        ("old_sha_knowledge".to_string(), "---\nid: knowledge\n---\n".to_string()),
    );
    scenario.pr_number = 88;

    let (server, state) = start_stateful_mock_server(scenario);
    let cfg = gitee_config(&server.base_url());
    let client = GitHostClient::new().unwrap();

    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let validation = validate_corpus(&concepts, &logic, &dag);

    let changes = vec![
        DraftChange {
            path: "concepts/perception.md".to_string(),
            card_type: CardType::Concept,
            card_id: "perception".to_string(),
            title: "感知".to_string(),
            action: DraftAction::Added,
            before_content: String::new(),
            after_content: "new concept content".to_string(),
        },
        DraftChange {
            path: "concepts/knowledge.md".to_string(),
            card_type: CardType::Concept,
            card_id: "knowledge".to_string(),
            title: "知识".to_string(),
            action: DraftAction::Modified,
            before_content: "old".to_string(),
            after_content: "updated concept content".to_string(),
        },
    ];

    let record = client
        .submit_contribution_pr(&cfg, &cfg.token, &changes, &dag, &validation, |_| {})
        .await
        .expect("Gitee PR submit should succeed");

    assert_eq!(record.platform, GitPlatform::Gitee);
    assert_eq!(record.pr_number, Some(88));
    assert!(record.branch_name.starts_with("contrib/"));

    // Verify Gitee never hit GitHub Device Flow
    let reqs = server.requests();
    assert!(!reqs.iter().any(|r| r.path.contains("/login/device/code")));

    let st = state.lock().unwrap();
    assert!(!st.created_branches.is_empty());
    assert_eq!(st.committed_files.len(), 2);

    // Gitee new file MUST use POST with `branch`; modified file MUST use PUT with `sha` & `branch`
    let new_commit = st
        .committed_files
        .iter()
        .find(|(_, p, _)| p == "concepts/perception.md")
        .expect("new file commit");
    assert_eq!(new_commit.0, "POST");
    assert!(new_commit.2.get("branch").and_then(|v| v.as_str()).is_some());

    let mod_commit = st
        .committed_files
        .iter()
        .find(|(_, p, _)| p == "concepts/knowledge.md")
        .expect("modified file commit");
    assert_eq!(mod_commit.0, "PUT");
    assert_eq!(mod_commit.2.get("sha").and_then(|v| v.as_str()), Some("old_sha_knowledge"));
    assert!(mod_commit.2.get("branch").and_then(|v| v.as_str()).is_some());
}

#[tokio::test]
async fn t1_f7_05_sync_upstream_and_fetch_pr_status() {
    let mut scenario = MockGitScenario::default();
    scenario.upstream_files.insert(
        "concepts/change.md".to_string(),
        std::fs::read_to_string(worldtree_e2e::seed_corpus_dir().join("concepts/change.md")).unwrap(),
    );
    scenario.upstream_files.insert(
        "logic/logic_knowledge_desert.md".to_string(),
        std::fs::read_to_string(worldtree_e2e::seed_corpus_dir().join("logic/logic_knowledge_desert.md")).unwrap(),
    );
    scenario.pr_state = "closed".to_string();
    scenario.pr_merged = true;

    let (server, _state) = start_stateful_mock_server(scenario);
    let cfg = github_config(&server.base_url());
    let client = GitHostClient::new().unwrap();

    let snapshot = client
        .sync_upstream_corpus(&cfg)
        .await
        .expect("sync upstream corpus");
    assert_eq!(snapshot.concepts.len(), 1);
    assert_eq!(snapshot.logic.len(), 1);
    assert_eq!(snapshot.head_sha.as_deref(), Some("abc123upstreamsha456"));

    let status = client
        .fetch_pr_status(&cfg, &cfg.token, 42)
        .await
        .expect("fetch PR status");
    assert_eq!(status.status, ContributionStatus::Merged);
}
