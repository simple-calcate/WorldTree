use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;
use worldtree_core::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, ExampleKind, GitClientOptions,
    GitPlatform, RepoConfig,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, start_stateful_mock_server};
use worldtree_tauri_lib::commands::{
    AppStateCore, ImportedMarkdownFile, delete_concept_card_impl, diff_card_draft_impl,
    export_corpus_dir_impl, export_jsonl_bundle_impl, import_corpus_dir_impl,
    import_markdown_files_impl, load_workspace_state_impl, revert_draft_impl,
    save_concept_card_impl, save_logic_card_impl, save_repo_config_impl,
    sync_upstream_corpus_impl,
};
use worldtree_tauri_lib::sanitize::sanitize_card_id;

fn contains_chinese(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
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
                content: "边界反例".to_string(),
                reason: "不符合定义".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "边界正例".to_string(),
                reason: "符合定义".to_string(),
            },
        ],
        dialogues: vec![],
        raw_markdown: None,
    }
}

#[test]
fn t2_f13_01_import_empty_or_invalid_dir_returns_chinese_error_without_mutation() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let empty_dir = TempWorkspace::blank_root();
    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");

    let err_empty_files = import_markdown_files_impl(&core, vec![])
        .expect_err("empty import file list must fail");
    assert!(contains_chinese(&err_empty_files), "expected Chinese error: {err_empty_files}");

    let err_empty_dir = import_corpus_dir_impl(&core, empty_dir.root().to_string_lossy().to_string())
        .expect_err("empty corpus dir must fail");
    assert!(contains_chinese(&err_empty_dir), "expected Chinese error: {err_empty_dir}");

    let missing_dir = empty_dir.root().join("does_not_exist_999");
    let err_missing_dir = import_corpus_dir_impl(&core, missing_dir.to_string_lossy().to_string())
        .expect_err("missing corpus dir must fail");
    assert!(contains_chinese(&err_missing_dir), "expected Chinese error: {err_missing_dir}");

    let err_bad_file = import_markdown_files_impl(
        &core,
        vec![ImportedMarkdownFile {
            kind: CardType::Concept,
            filename: "../escape.md".to_string(),
            content: "---\nid: escape\ntitle: 越界\n---\n\n## 直白定义\n测试\n".to_string(),
        }],
    )
    .expect_err("traversal filename must fail");
    assert!(contains_chinese(&err_bad_file), "expected Chinese error: {err_bad_file}");

    let st = load_workspace_state_impl(&core).unwrap();
    assert_eq!(st.concepts.len(), 8);
    assert_eq!(st.logic_cards.len(), 3);
}

#[test]
fn t2_f13_02_export_to_unwritable_path_returns_structured_error() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let blocker = TempWorkspace::blank_root();
    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");

    // Passing a regular file as target directory fails deterministically
    let file_path = blocker.root().join("not_a_directory");
    fs::write(&file_path, b"occupied").expect("write blocker file");

    let err_jsonl = export_jsonl_bundle_impl(
        &core,
        Some(file_path.to_string_lossy().to_string()),
        Some(true),
    )
    .expect_err("export jsonl to file path must fail");
    assert!(!err_jsonl.is_empty());

    let err_corpus = export_corpus_dir_impl(&core, Some(file_path.to_string_lossy().to_string()))
        .expect_err("export corpus to file path must fail");
    assert!(!err_corpus.is_empty());

    // Also test a read-only parent directory (0o555)
    let ro_dir = blocker.root().join("readonly_parent");
    fs::create_dir_all(&ro_dir).unwrap();
    fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let ro_target = ro_dir.join("nested_out");
    let ro_res = export_jsonl_bundle_impl(
        &core,
        Some(ro_target.to_string_lossy().to_string()),
        Some(true),
    );
    fs::set_permissions(&ro_dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(ro_res.is_err(), "writing into 0o555 dir must return Err");
}

#[test]
fn t2_f13_03_path_traversal_and_id_collision_rejected_cleanly() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");

    let ws_concepts = app_data.root().join("workspace/concepts");
    let before_files: Vec<String> = fs::read_dir(&ws_concepts)
        .unwrap()
        .filter_map(|e| e.ok().and_then(|x| x.file_name().into_string().ok()))
        .collect();

    assert!(contains_chinese(&sanitize_card_id("").unwrap_err()));
    let empty_orig_err = save_concept_card_impl(
        &core,
        Some(String::new()),
        valid_concept("valid_temp_id", "测试", "测试 [[变化]]"),
    )
    .expect_err("empty original_id must be rejected");
    assert!(contains_chinese(&empty_orig_err), "{empty_orig_err}");

    for bad_id in ["../escape", "..\\bad", "sub/escape", "a:b", ".hidden"] {
        let card = valid_concept(bad_id, "非法标识", "测试 [[变化]]");
        let err = save_concept_card_impl(&core, None, card)
            .expect_err(&format!("bad id '{bad_id}' should be rejected"));
        assert!(contains_chinese(&err), "expected Chinese error for '{bad_id}': {err}");
    }

    let del_err = delete_concept_card_impl(&core, "../../pwn".to_string())
        .expect_err("traversal delete must fail");
    assert!(contains_chinese(&del_err), "{del_err}");

    let bad_cfg = RepoConfig {
        concepts_dir: "../../etc".to_string(),
        ..RepoConfig::default()
    };
    let cfg_err = save_repo_config_impl(&core, bad_cfg)
        .expect_err("traversal concepts_dir must fail");
    assert!(contains_chinese(&cfg_err), "{cfg_err}");

    // Colliding IDs: rename person -> knowledge, empty-ID auto-slug "知识" -> "knowledge", logic rename collision
    let person = load_workspace_state_impl(&core)
        .unwrap()
        .concepts
        .into_iter()
        .find(|c| c.id == "person")
        .expect("person card");
    let mut rename_collide = person.clone();
    rename_collide.id = "knowledge".to_string();
    let rename_err = save_concept_card_impl(&core, Some("person".to_string()), rename_collide)
        .expect_err("renaming person to existing knowledge must fail");
    assert!(contains_chinese(&rename_err) && rename_err.contains("knowledge"), "{rename_err}");

    let auto_slug_collide = valid_concept("", "知识", "测试 [[变化]]。");
    let auto_err = save_concept_card_impl(&core, None, auto_slug_collide)
        .expect_err("empty ID auto-slugging to existing 'knowledge' must fail");
    assert!(contains_chinese(&auto_err) && auto_err.contains("knowledge"), "{auto_err}");

    let st_mid = load_workspace_state_impl(&core).unwrap();
    if st_mid.logic_cards.len() >= 2 {
        let target_id = st_mid.logic_cards[0].id.clone();
        let mut l2 = st_mid.logic_cards[1].clone();
        let orig_l2 = l2.id.clone();
        l2.id = target_id.clone();
        let logic_err = save_logic_card_impl(&core, Some(orig_l2), l2)
            .expect_err("colliding logic rename must fail");
        assert!(contains_chinese(&logic_err) && logic_err.contains(&target_id), "{logic_err}");
    }

    let after_files: Vec<String> = fs::read_dir(&ws_concepts)
        .unwrap()
        .filter_map(|e| e.ok().and_then(|x| x.file_name().into_string().ok()))
        .collect();
    assert_eq!(before_files.len(), after_files.len());
}

#[test]
fn t2_f13_04_revert_nonexistent_and_diff_unmodified_idempotent() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");

    let r1 = revert_draft_impl(&core, CardType::Concept, "nonexistent_card_xyz".to_string())
        .expect("revert nonexistent concept should be safe no-op");
    assert!(r1.draft_changes.is_empty());

    let r2 = revert_draft_impl(&core, CardType::Logic, "nonexistent_logic_xyz".to_string())
        .expect("revert nonexistent logic should be safe no-op");
    assert!(r2.draft_changes.is_empty());

    let r3 = revert_draft_impl(&core, CardType::Concept, "knowledge".to_string())
        .expect("revert unmodified concept should be safe no-op");
    assert!(r3.draft_changes.is_empty());

    let diff_unmod = diff_card_draft_impl(&core, CardType::Concept, "knowledge".to_string())
        .expect("diff unmodified concept");
    assert!(
        diff_unmod.iter().all(|l| format!("{:?}", l.kind) == "Same"),
        "unmodified card should have no added/removed diff lines"
    );

    // Delete & recreate card cleanly
    let after_del = delete_concept_card_impl(&core, "person".to_string()).expect("delete person");
    assert!(!after_del.concepts.iter().any(|c| c.id == "person"));
    let restored = revert_draft_impl(&core, CardType::Concept, "person".to_string())
        .expect("revert deleted person");
    assert!(restored.concepts.iter().any(|c| c.id == "person"));
}

#[test]
fn t2_f13_05_offline_sync_failure_preserves_local_drafts() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let core = AppStateCore::open_with_options(
        app_data.root().to_path_buf(),
        exports.root().to_path_buf(),
        GitClientOptions {
            fork_poll_attempts: 2,
            fork_poll_interval: Duration::from_millis(10),
            request_timeout: Duration::from_secs(2),
        },
    )
    .expect("open core");

    // Create dirty local draft
    let draft_card = valid_concept("local_offline_draft", "离线草稿", "依赖 [[变化]] 的本地编辑。");
    save_concept_card_impl(&core, None, draft_card).expect("save local draft");

    // Bind & drop TcpListener to obtain guaranteed closed local port
    let closed_port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    save_repo_config_impl(
        &core,
        RepoConfig {
            platform: GitPlatform::GitHub,
            owner: "simple-calcate".to_string(),
            repo: "WorldTree".to_string(),
            base_branch: "main".to_string(),
            api_base_url: Some(format!("http://127.0.0.1:{closed_port}")),
            ..RepoConfig::default()
        },
    )
    .expect("save unreachable repo config");

    let rt = tokio::runtime::Runtime::new().unwrap();
    let err_conn = rt
        .block_on(sync_upstream_corpus_impl(&core, Some(false)))
        .expect_err("sync against closed port must fail");
    assert!(contains_chinese(&err_conn), "{err_conn}");

    // Also test HTTP 500 response from MockGitServer
    let mut err_scenario = MockGitScenario::default();
    err_scenario.auth_error_status = Some(500);
    let (server_500, _) = start_stateful_mock_server(err_scenario);
    save_repo_config_impl(
        &core,
        RepoConfig {
            platform: GitPlatform::GitHub,
            owner: "simple-calcate".to_string(),
            repo: "WorldTree".to_string(),
            base_branch: "main".to_string(),
            api_base_url: Some(server_500.base_url()),
            ..RepoConfig::default()
        },
    )
    .expect("save 500 repo config");
    let err_http = rt
        .block_on(sync_upstream_corpus_impl(&core, Some(false)))
        .expect_err("sync against 500 mock server must fail");
    assert!(contains_chinese(&err_http), "{err_http}");

    // Verify local dirty draft & disk .md file are intact
    let state = load_workspace_state_impl(&core).unwrap();
    assert!(state.concepts.iter().any(|c| c.id == "local_offline_draft"));
    assert!(
        state
            .draft_changes
            .iter()
            .any(|d| d.card_id == "local_offline_draft")
    );
    assert!(
        app_data
            .root()
            .join("workspace/concepts/local_offline_draft.md")
            .is_file()
    );
}
