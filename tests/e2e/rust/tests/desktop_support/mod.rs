#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use worldtree_core::{
    BoundaryExample, ConceptCard, ConceptStatus, DialogueBranch, DialogueRole, DialogueTurn,
    DialogueType, ExampleKind, GitClientOptions, GitPlatform, LogicCard, LogicType, RepoConfig,
};
use worldtree_desktop::DesktopAppController;
use worldtree_e2e::{CliOutput, repo_root};

pub fn resolve_worldtree_desktop_bin() -> PathBuf {
    if let Ok(p) = std::env::var("WORLDTREE_DESKTOP_BIN") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return pb;
        }
    }
    let root = repo_root();
    for candidate in [
        root.join("target/debug/worldtree-desktop"),
        root.join("target/release/worldtree-desktop"),
    ] {
        if candidate.exists() {
            return candidate;
        }
    }
    panic!(
        "worldtree-desktop binary not found; build it with `PATH=/usr/bin:$PATH RUSTC=/usr/bin/rustc cargo build -p worldtree-desktop`"
    );
}

pub fn run_worldtree_desktop(args: &[&str]) -> CliOutput {
    run_worldtree_desktop_with_env(args, &[])
}

pub fn run_worldtree_desktop_with_env(args: &[&str], envs: &[(&str, &str)]) -> CliOutput {
    let bin = resolve_worldtree_desktop_bin();
    let mut cmd = Command::new(&bin);
    cmd.args(args)
        .current_dir(repo_root())
        .env(
            "PATH",
            format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default()),
        )
        .env("RUSTC", "/usr/bin/rustc");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to execute {}: {e}", bin.display()));
    CliOutput {
        status_code: out.status.code(),
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}

pub fn desktop_crate_dir() -> PathBuf {
    repo_root().join("crates").join("worldtree-desktop")
}

pub fn collect_rs_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(collect_rs_files(&path));
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

pub fn make_valid_concept(
    id: &str,
    title: &str,
    status: ConceptStatus,
    definition: &str,
    criterion: &str,
) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status,
        aliases: vec![format!("{title}别名")],
        definition: definition.to_string(),
        anchor_criterion: criterion.to_string(),
        examples: vec![
            BoundaryExample {
                id: format!("ex_{id}_neg"),
                kind: ExampleKind::Negative,
                content: "缺少核心操作条件的对照案例".to_string(),
                reason: "不满足定义必要条件".to_string(),
            },
            BoundaryExample {
                id: format!("ex_{id}_pos"),
                kind: ExampleKind::Positive,
                content: "完整满足定义与判据的实测案例".to_string(),
                reason: "具备全部可观测前提".to_string(),
            },
        ],
        dialogues: vec![DialogueBranch {
            id: format!("dlg_{id}_1"),
            title: "边界压测追问".to_string(),
            branch_type: DialogueType::BoundaryProbe,
            turns: vec![
                DialogueTurn {
                    id: format!("turn_{id}_1"),
                    role: DialogueRole::User,
                    content: format!("如果移除 {title} 的核心判据条件，还能成立吗？"),
                },
                DialogueTurn {
                    id: format!("turn_{id}_2"),
                    role: DialogueRole::Assistant,
                    content: format!("不能，缺少必要操作条件时不再属于 {title}。"),
                },
            ],
        }],
        raw_markdown: None,
    }
}

pub fn make_valid_logic(
    id: &str,
    title: &str,
    category: LogicType,
    related: Vec<&str>,
    premise: &str,
    steps: Vec<&str>,
    conclusion: &str,
) -> LogicCard {
    LogicCard {
        id: id.to_string(),
        title: title.to_string(),
        category,
        related_concepts: related.into_iter().map(str::to_string).collect(),
        premise: premise.to_string(),
        steps: steps.into_iter().map(str::to_string).collect(),
        conclusion: conclusion.to_string(),
        raw_markdown: None,
    }
}

pub fn configure_mock_github(ctrl: &mut DesktopAppController, base_url: &str, token: &str) {
    ctrl.set_git_client_options(GitClientOptions {
        request_timeout: std::time::Duration::from_secs(10),
        fork_poll_interval: std::time::Duration::from_millis(5),
        fork_poll_attempts: 4,
    })
    .expect("set git client options");

    ctrl.update_repo_config(RepoConfig {
        platform: GitPlatform::GitHub,
        owner: "simple-calcate".to_string(),
        repo: "WorldTree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "desktop_client_id".to_string(),
        oauth_client_secret: String::new(),
        token: token.to_string(),
        username: "mock-contributor".to_string(),
        api_base_url: Some(base_url.to_string()),
        oauth_base_url: Some(base_url.to_string()),
    })
    .expect("update github repo config");
}

pub fn configure_mock_gitee(ctrl: &mut DesktopAppController, base_url: &str, token: &str) {
    ctrl.set_git_client_options(GitClientOptions {
        request_timeout: std::time::Duration::from_secs(10),
        fork_poll_interval: std::time::Duration::from_millis(5),
        fork_poll_attempts: 4,
    })
    .expect("set git client options");

    ctrl.update_repo_config(RepoConfig {
        platform: GitPlatform::Gitee,
        owner: "simple-calcate".to_string(),
        repo: "WorldTree".to_string(),
        base_branch: "main".to_string(),
        concepts_dir: "concepts".to_string(),
        logic_dir: "logic".to_string(),
        oauth_client_id: "gitee_client_id".to_string(),
        oauth_client_secret: "gitee_client_secret".to_string(),
        token: token.to_string(),
        username: "mock-contributor".to_string(),
        api_base_url: Some(format!("{base_url}/api/v5")),
        oauth_base_url: Some(base_url.to_string()),
    })
    .expect("update gitee repo config");
}
