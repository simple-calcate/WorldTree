use serde_json::Value;
use std::fs;
use std::process::Command;
use std::time::Duration;
use worldtree_core::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, ContributionStatus, DeviceTokenPoll,
    DialogueBranch, DialogueRole, DialogueTurn, DialogueType, DiffLineKind, ExampleKind,
    GitClientOptions, GitPlatform, LogicCard, LogicType, RepoConfig,
};
use worldtree_e2e::{MockGitScenario, TempWorkspace, repo_root, start_stateful_mock_server};
use worldtree_tauri_lib::commands::{
    AppStateCore, ImportedMarkdownFile, claim_redlink_impl, diff_card_draft_impl,
    export_corpus_dir_impl, export_jsonl_bundle_impl, github_device_code_poll_impl,
    github_device_code_start_impl, import_corpus_dir_impl, import_markdown_files_impl,
    load_workspace_state_impl, refresh_contribution_statuses_impl, revert_all_drafts_impl,
    revert_draft_impl, save_concept_card_impl, save_logic_card_impl, save_repo_config_impl,
    set_workspace_dir_impl, submit_pr_impl, sync_upstream_corpus_impl,
};

fn path_with_usr_bin() -> String {
    format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default())
}

fn valid_concept(id: &str, title: &str, definition: &str) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: definition.to_string(),
        anchor_criterion: String::new(),
        examples: vec![
            BoundaryExample {
                id: format!("{id}_neg"),
                kind: ExampleKind::Negative,
                content: "未满足判据的反例情景".to_string(),
                reason: "缺少必要条件".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "满足判据的正例情景".to_string(),
                reason: "符合定义要求".to_string(),
            },
        ],
        dialogues: vec![DialogueBranch {
            id: format!("{id}_br1"),
            title: "递归拆解".to_string(),
            branch_type: DialogueType::RecursiveUnpacking,
            turns: vec![
                DialogueTurn {
                    id: format!("{id}_t1"),
                    role: DialogueRole::User,
                    content: format!("请拆解「{title}」的底层依赖。"),
                },
                DialogueTurn {
                    id: format!("{id}_t2"),
                    role: DialogueRole::Assistant,
                    content: format!("「{title}」直接依据其定义中的前提条件进行判定。"),
                },
            ],
        }],
        raw_markdown: None,
    }
}

#[test]
fn t1_f13_01_tauri_backend_compiles_isolated_without_desktop_or_libgit2() {
    let root = repo_root();
    let tauri_manifest = root.join("src-tauri").join("Cargo.toml");
    let path_env = path_with_usr_bin();

    let chk = Command::new("/usr/bin/cargo")
        .args([
            "check",
            "--manifest-path",
            tauri_manifest.to_str().unwrap(),
            "--offline",
        ])
        .current_dir(&root)
        .env("PATH", &path_env)
        .env("RUSTC", "/usr/bin/rustc")
        .output()
        .expect("run cargo check on src-tauri");
    assert!(
        chk.status.success(),
        "src-tauri cargo check failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&chk.stdout),
        String::from_utf8_lossy(&chk.stderr)
    );

    let forbidden = [
        "gpui-pre",
        "ely-gpui-component",
        "wayland-client",
        "x11",
        "libgit2-sys",
        "git2",
        "openssl-sys",
    ];
    for pkg in forbidden {
        let tree_android = Command::new("/usr/bin/cargo")
            .args([
                "tree",
                "--manifest-path",
                tauri_manifest.to_str().unwrap(),
                "--offline",
                "--target",
                "aarch64-linux-android",
                "-i",
                pkg,
            ])
            .current_dir(&root)
            .env("PATH", &path_env)
            .env("RUSTC", "/usr/bin/rustc")
            .output()
            .expect("run cargo tree on src-tauri");
        let stdout = String::from_utf8_lossy(&tree_android.stdout);
        let stderr = String::from_utf8_lossy(&tree_android.stderr);
        assert!(
            !tree_android.status.success() || !stdout.contains(pkg),
            "forbidden crate {pkg} found in src-tauri Android tree:\n{stdout}"
        );
        if !tree_android.status.success() {
            assert!(
                stderr.contains("did not match any packages"),
                "unexpected cargo tree failure for {pkg}: {stderr}"
            );
        }
    }

    // Verify public run() symbol and all 23 registered handlers in src-tauri/src/lib.rs
    let _run_fn: fn() = worldtree_tauri_lib::run;
    let lib_src = fs::read_to_string(root.join("src-tauri/src/lib.rs")).expect("read src-tauri lib.rs");
    let expected_handlers = [
        "commands::load_workspace_state",
        "commands::set_workspace_dir",
        "commands::save_concept_card",
        "commands::save_logic_card",
        "commands::delete_concept_card",
        "commands::delete_logic_card",
        "commands::claim_redlink",
        "commands::diff_card_draft",
        "commands::revert_draft",
        "commands::revert_all_drafts",
        "commands::reset_to_seed",
        "commands::import_corpus_dir",
        "commands::import_markdown_files",
        "commands::export_corpus_dir",
        "commands::export_jsonl_bundle",
        "commands::save_repo_config",
        "commands::sync_upstream_corpus",
        "commands::github_device_code_start",
        "commands::github_device_code_poll",
        "commands::gitee_oauth_authorize_url",
        "commands::exchange_gitee_oauth_code",
        "commands::submit_pr",
        "commands::refresh_contribution_statuses",
    ];
    assert_eq!(expected_handlers.len(), 23);
    for h in expected_handlers {
        assert!(lib_src.contains(h), "missing handler {h} in src-tauri/src/lib.rs");
    }
}

#[test]
fn t1_f13_02_tauri_config_and_capabilities_android_sandbox() {
    let root = repo_root();
    let conf_raw = fs::read_to_string(root.join("src-tauri/tauri.conf.json"))
        .expect("read src-tauri/tauri.conf.json");
    let conf: Value = serde_json::from_str(&conf_raw).expect("parse tauri.conf.json");

    assert_eq!(conf["productName"], "WorldTree");
    assert_eq!(conf["identifier"], "org.worldtree.knowledgemap");
    assert_eq!(conf["build"]["frontendDist"], "../dist");
    assert_eq!(conf["bundle"]["active"], true);
    assert!(
        conf["bundle"]["android"]["minSdkVersion"]
            .as_u64()
            .is_some_and(|v| v >= 24),
        "expected android.minSdkVersion >= 24"
    );
    let min_w = conf["app"]["windows"][0]["minWidth"].as_u64().unwrap_or(9999);
    let min_h = conf["app"]["windows"][0]["minHeight"].as_u64().unwrap_or(9999);
    assert!(min_w <= 390, "minWidth {min_w} exceeds mobile 390px");
    assert!(min_h <= 844, "minHeight {min_h} exceeds mobile 844px");

    let cap_raw = fs::read_to_string(root.join("src-tauri/capabilities/default.json"))
        .expect("read src-tauri/capabilities/default.json");
    let cap: Value = serde_json::from_str(&cap_raw).expect("parse capabilities/default.json");
    let windows = cap["windows"].as_array().expect("windows array");
    assert!(windows.iter().any(|w| w == "main"));

    let perms: Vec<&str> = cap["permissions"]
        .as_array()
        .expect("permissions array")
        .iter()
        .filter_map(|p| p.as_str())
        .collect();
    for required in [
        "core:default",
        "opener:default",
        "dialog:default",
        "fs:default",
        "fs:allow-appdata-read-recursive",
        "fs:allow-appdata-write-recursive",
        "fs:allow-document-read-recursive",
        "fs:allow-document-write-recursive",
    ] {
        assert!(
            perms.contains(&required),
            "missing sandbox capability {required} in default.json"
        );
    }
}

#[test]
fn t1_f13_03_sandbox_init_from_seed_and_persistence_across_restart() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let alt_workspace = TempWorkspace::blank_root();

    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open AppStateCore");
    let initial = load_workspace_state_impl(&core).expect("load initial workspace");
    assert_eq!(initial.concepts.len(), 8);
    assert_eq!(initial.logic_cards.len(), 3);
    assert!(initial.dag_report.max_depth >= 3);
    assert!(initial.validation_report.can_submit);
    assert!(app_data.root().join("workspace").is_dir());

    let added_concept = valid_concept(
        "t1_sandbox_concept",
        "沙盒持久化概念",
        "依赖 [[变化]] 的可测试概念。",
    );
    let after_concept = save_concept_card_impl(&core, None, added_concept).expect("save concept");
    assert_eq!(after_concept.concepts.len(), 9);
    assert!(after_concept.validation_report.can_submit);

    let added_logic = LogicCard {
        id: "t1_sandbox_logic".to_string(),
        title: "沙盒推理测试".to_string(),
        category: LogicType::ConceptAxiomDeduction,
        related_concepts: vec!["t1_sandbox_concept".to_string()],
        premise: "已知 [[沙盒持久化概念]] 依赖 [[变化]]。".to_string(),
        steps: vec![
            "第一步检查基础概念定义。".to_string(),
            "第二步验证依赖层级变化。".to_string(),
        ],
        conclusion: "沙盒持久化链路有效。".to_string(),
        raw_markdown: None,
    };
    let after_logic = save_logic_card_impl(&core, None, added_logic).expect("save logic");
    assert_eq!(after_logic.logic_cards.len(), 4);

    let cfg = RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "sandbox-org".to_string(),
        repo: "sandbox-repo".to_string(),
        base_branch: "master".to_string(),
        ..RepoConfig::default()
    };
    save_repo_config_impl(&core, cfg).expect("save repo config");
    drop(core);

    // Simulated restart on same appDataDir
    let core_restarted =
        AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
            .expect("reopen AppStateCore");
    let reloaded = load_workspace_state_impl(&core_restarted).expect("load restarted workspace");
    assert!(reloaded.concepts.iter().any(|c| c.id == "t1_sandbox_concept"));
    assert!(reloaded.logic_cards.iter().any(|l| l.id == "t1_sandbox_logic"));
    assert_eq!(reloaded.repo_config.platform, GitPlatform::Gitee);
    assert_eq!(reloaded.repo_config.owner, "sandbox-org");
    assert!(reloaded.draft_changes.len() >= 2);

    // Switch workspace directory and verify active_workspace.json persists across restart
    let switched = set_workspace_dir_impl(
        &core_restarted,
        alt_workspace.root().to_string_lossy().to_string(),
    )
    .expect("set workspace dir");
    assert_eq!(switched.concepts.len(), 8);
    assert!(app_data.root().join("active_workspace.json").is_file());
    save_concept_card_impl(
        &core_restarted,
        None,
        valid_concept("alt_ws_card", "副工作区卡片", "依赖 [[变化]]。"),
    )
    .expect("save concept in alt workspace");
    drop(core_restarted);

    let core_restarted_2 =
        AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
            .expect("reopen after workspace switch");
    let reloaded_alt = load_workspace_state_impl(&core_restarted_2).expect("load alt workspace");
    assert_eq!(
        reloaded_alt.workspace_dir,
        alt_workspace.root().to_string_lossy()
    );
    assert!(reloaded_alt.concepts.iter().any(|c| c.id == "alt_ws_card"));
}

#[test]
fn t1_f13_04_sandbox_import_export_corpus_and_jsonl_bundle() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let corpus_dir = TempWorkspace::blank_root();
    let jsonl_dir = TempWorkspace::blank_root();

    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");
    save_concept_card_impl(
        &core,
        None,
        valid_concept("export_probe", "导出检验", "依赖 [[变化]] 的可导出定义。"),
    )
    .expect("save export_probe");

    let dir_out = export_corpus_dir_impl(
        &core,
        Some(corpus_dir.root().to_string_lossy().to_string()),
    )
    .expect("export corpus dir");
    assert_eq!(dir_out.concepts_count, 9);
    assert_eq!(dir_out.logic_count, 3);
    assert!(corpus_dir.root().join("concepts/export_probe.md").is_file());
    assert!(corpus_dir.root().join("logic").is_dir());

    let jsonl_out = export_jsonl_bundle_impl(
        &core,
        Some(jsonl_dir.root().to_string_lossy().to_string()),
        Some(true),
    )
    .expect("export jsonl bundle");
    assert!(jsonl_out.bundle.stats.merged_samples >= 28);
    assert!(jsonl_dir.root().join("export_stats.json").is_file());

    for fname in [
        "concepts_qa.jsonl",
        "recursive_dialogues.jsonl",
        "logic_reasoning.jsonl",
        "dataset_merged.jsonl",
    ] {
        let p = jsonl_dir.root().join(fname);
        assert!(p.is_file(), "missing {fname}");
        let raw = fs::read_to_string(&p).expect("read jsonl");
        let lines: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(!lines.is_empty(), "{fname} should not be empty");
        for line in lines {
            let parsed: Value = serde_json::from_str(line).expect("parse jsonl line");
            let msgs = parsed["messages"].as_array().expect("messages array");
            assert!(msgs.len() >= 3);
            for m in msgs {
                let role = m["role"].as_str().unwrap_or("");
                assert!(["system", "user", "assistant"].contains(&role));
                assert!(!m["content"].as_str().unwrap_or("").is_empty());
            }
        }
    }

    // Import exported corpus dir & single markdown file into fresh AppStateCore
    let app_data2 = TempWorkspace::blank_root();
    let exports2 = TempWorkspace::blank_root();
    let core2 = AppStateCore::open(app_data2.root().to_path_buf(), exports2.root().to_path_buf())
        .expect("open core2");
    let imported_dir = import_corpus_dir_impl(
        &core2,
        corpus_dir.root().to_string_lossy().to_string(),
    )
    .expect("import corpus dir");
    assert_eq!(imported_dir.imported_concepts, 9);
    assert_eq!(imported_dir.imported_logic, 3);
    assert!(
        imported_dir
            .state
            .concepts
            .iter()
            .any(|c| c.id == "export_probe")
    );

    let md_import = import_markdown_files_impl(
        &core2,
        vec![ImportedMarkdownFile {
            kind: CardType::Concept,
            filename: "single_import.md".to_string(),
            content: "---\nid: single_import\ntitle: 单文件导入\nstatus: active\n---\n\n## 直白定义\n依赖 [[变化]]。\n\n## 边界与反例\n- [反例] 缺失条件 — 原因：不满足要求。\n".to_string(),
        }],
    )
    .expect("import markdown file");
    assert_eq!(md_import.imported_concepts, 1);
    assert!(
        md_import
            .state
            .concepts
            .iter()
            .any(|c| c.id == "single_import")
    );
}

#[test]
fn t1_f13_05_claim_redlink_diff_revert_sync_and_pr_with_mock_server() {
    let mut scenario = MockGitScenario::default();
    scenario.fork_poll_404_count = 1;
    scenario.upstream_files.insert(
        "concepts/remote_synced.md".to_string(),
        "---\nid: remote_synced\ntitle: 远端同步词\nstatus: anchor\n---\n\n## 直白定义\n远端定义。\n\n## 观测判据\n可直接观察记录。\n\n## 边界与反例\n- [反例] 不可观察假设 — 原因：缺少观测条件。\n".to_string(),
    );
    let (server, mock_state) = start_stateful_mock_server(scenario);

    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let git_opts = GitClientOptions {
        fork_poll_attempts: 4,
        fork_poll_interval: Duration::from_millis(10),
        request_timeout: Duration::from_secs(5),
    };
    let core = AppStateCore::open_with_options(
        app_data.root().to_path_buf(),
        exports.root().to_path_buf(),
        git_opts,
    )
    .expect("open core with mock options");

    // 1. Claim redlink '感知'
    let claimed = claim_redlink_impl(&core, "感知".to_string()).expect("claim redlink");
    assert_eq!(claimed.card.title, "感知");
    let claimed_id = claimed.card.id.clone();
    assert!(
        !claimed
            .state
            .dag_report
            .red_links
            .iter()
            .any(|r| r.term == "感知")
    );

    // 2. Edit claimed card & inspect diff
    let edited_claim = valid_concept(&claimed_id, "感知", "有机体对 [[变化]] 信号的接收过程。");
    save_concept_card_impl(&core, Some(claimed_id.clone()), edited_claim).expect("save claimed");
    let diff = diff_card_draft_impl(&core, CardType::Concept, claimed_id.clone()).expect("diff");
    assert!(diff.iter().any(|d| d.kind == DiffLineKind::Added));

    // 3. Edit an existing card, test single revert & revert_all_drafts
    let mut kn = load_workspace_state_impl(&core)
        .unwrap()
        .concepts
        .into_iter()
        .find(|c| c.id == "knowledge")
        .expect("knowledge card");
    kn.definition = format!("{} 临时改动。", kn.definition);
    save_concept_card_impl(&core, Some("knowledge".to_string()), kn).expect("edit knowledge");
    let after_revert_one =
        revert_draft_impl(&core, CardType::Concept, "knowledge".to_string()).expect("revert one");
    assert!(
        !after_revert_one
            .draft_changes
            .iter()
            .any(|d| d.card_id == "knowledge")
    );
    assert!(
        after_revert_one
            .draft_changes
            .iter()
            .any(|d| d.card_id == claimed_id)
    );

    // Also verify revert_all_drafts works cleanly, then re-apply claimed card for sync & PR
    let after_revert_all = revert_all_drafts_impl(&core).expect("revert all");
    assert!(after_revert_all.draft_changes.is_empty());

    save_concept_card_impl(
        &core,
        None,
        valid_concept(&claimed_id, "感知", "有机体对 [[变化]] 信号的接收过程。"),
    )
    .expect("re-save claimed card");

    // 4. Configure mock GitHub server and sync upstream (preserving dirty local draft)
    let cfg = RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".to_string(),
        repo: "WorldTree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "cid_mock".to_string(),
        oauth_client_secret: String::new(),
        token: String::new(),
        username: String::new(),
        api_base_url: Some(server.base_url()),
        oauth_base_url: Some(server.base_url()),
    };
    save_repo_config_impl(&core, cfg).expect("save mock repo config");

    let rt = tokio::runtime::Runtime::new().unwrap();
    let sync_res = rt
        .block_on(sync_upstream_corpus_impl(&core, Some(false)))
        .expect("sync upstream");
    assert!(sync_res.outcome.preserved_dirty_ids.contains(&claimed_id));
    assert!(sync_res.state.concepts.iter().any(|c| c.id == "remote_synced"));

    // 5. Device Flow auth + Submit PR + Refresh status
    let dev_code = rt
        .block_on(github_device_code_start_impl(&core, Some("cid_mock".to_string())))
        .expect("device code start");
    assert_eq!(dev_code.user_code, "WT88-2026");

    let poll = rt
        .block_on(github_device_code_poll_impl(
            &core,
            dev_code.device_code,
            Some("cid_mock".to_string()),
        ))
        .expect("device code poll");
    assert_eq!(
        poll,
        DeviceTokenPoll::Authorized {
            access_token: "gho_mock_token_123".to_string(),
            username: "mock-contributor".to_string(),
        }
    );

    let mut progress_snapshots = Vec::new();
    let pr_outcome = rt
        .block_on(submit_pr_impl(&core, None, |steps| {
            progress_snapshots.push(steps.to_vec());
        }))
        .expect("submit pr");
    assert!(!progress_snapshots.is_empty());
    assert_eq!(pr_outcome.record.pr_number, Some(42));
    assert!(pr_outcome.state.draft_changes.is_empty());
    assert_eq!(pr_outcome.state.contributions.len(), 1);

    mock_state.lock().unwrap().pr_merged = true;
    mock_state.lock().unwrap().pr_state = "closed".to_string();
    let refreshed = rt
        .block_on(refresh_contribution_statuses_impl(&core))
        .expect("refresh contribution statuses");
    assert_eq!(refreshed.contributions[0].status, ContributionStatus::Merged);
}
