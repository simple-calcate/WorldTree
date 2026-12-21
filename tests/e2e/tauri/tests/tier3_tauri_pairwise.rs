use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use worldtree_core::{
    BoundaryExample, ConceptCard, ConceptStatus, DialogueBranch, DialogueRole, DialogueTurn,
    DialogueType, ExampleKind,
};
use worldtree_e2e::{TempWorkspace, repo_root};
use worldtree_tauri_lib::commands::{
    AppStateCore, export_jsonl_bundle_impl, save_concept_card_impl, set_workspace_dir_impl,
};

fn ensure_cli_binary() -> PathBuf {
    if let Ok(p) = std::env::var("WORLDTREE_CLI_BIN") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return pb;
        }
    }
    let root = repo_root();
    let debug_bin = root.join("target/debug/worldtree-cli");
    if debug_bin.is_file() {
        return debug_bin;
    }
    let release_bin = root.join("target/release/worldtree-cli");
    if release_bin.is_file() {
        return release_bin;
    }

    let out = Command::new("/usr/bin/cargo")
        .args(["build", "--offline", "-p", "worldtree-cli"])
        .current_dir(&root)
        .env(
            "PATH",
            format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default()),
        )
        .env("RUSTC", "/usr/bin/rustc")
        .output()
        .expect("build worldtree-cli");
    assert!(
        out.status.success(),
        "cargo build -p worldtree-cli failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    debug_bin
}

#[test]
fn t3_14_f13_f8_tauri_vs_cli_jsonl_parity() {
    let app_data = TempWorkspace::blank_root();
    let exports = TempWorkspace::blank_root();
    let ws = TempWorkspace::from_seed();
    let tauri_out = TempWorkspace::blank_root();
    let cli_out = TempWorkspace::blank_root();

    let core = AppStateCore::open(app_data.root().to_path_buf(), exports.root().to_path_buf())
        .expect("open core");
    set_workspace_dir_impl(&core, ws.root().to_string_lossy().to_string())
        .expect("point Tauri core to temp workspace");

    let extra = ConceptCard {
        id: "parity_probe".to_string(),
        title: "一致性检验".to_string(),
        status: ConceptStatus::Active,
        aliases: vec![],
        definition: "通过 [[变化]] 观测得出的对照概念。".to_string(),
        anchor_criterion: String::new(),
        examples: vec![
            BoundaryExample {
                id: "pp_neg".to_string(),
                kind: ExampleKind::Negative,
                content: "无法观测的臆测".to_string(),
                reason: "缺少观测判据".to_string(),
            },
            BoundaryExample {
                id: "pp_pos".to_string(),
                kind: ExampleKind::Positive,
                content: "有明确记录的变化过程".to_string(),
                reason: "满足依赖定义".to_string(),
            },
        ],
        dialogues: vec![DialogueBranch {
            id: "pp_br1".to_string(),
            title: "边界追问".to_string(),
            branch_type: DialogueType::BoundaryProbe,
            turns: vec![
                DialogueTurn {
                    id: "pp_t1".to_string(),
                    role: DialogueRole::User,
                    content: "如果不依赖变化会怎样？".to_string(),
                },
                DialogueTurn {
                    id: "pp_t2".to_string(),
                    role: DialogueRole::Assistant,
                    content: "脱离可观测变化则无法给出检验标准。".to_string(),
                },
            ],
        }],
        raw_markdown: None,
    };
    save_concept_card_impl(&core, None, extra).expect("save extra card");

    let tauri_res = export_jsonl_bundle_impl(
        &core,
        Some(tauri_out.root().to_string_lossy().to_string()),
        Some(true),
    )
    .expect("tauri export_jsonl_bundle");

    let cli_bin = ensure_cli_binary();
    let cli_run = Command::new(&cli_bin)
        .args([
            "export",
            "--root",
            ws.root().to_str().unwrap(),
            "--out",
            cli_out.root().to_str().unwrap(),
        ])
        .current_dir(repo_root())
        .output()
        .expect("run worldtree-cli export");
    assert!(
        cli_run.status.success(),
        "worldtree-cli export failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&cli_run.stdout),
        String::from_utf8_lossy(&cli_run.stderr)
    );

    let tauri_stats: Value = serde_json::from_str(
        &fs::read_to_string(tauri_out.root().join("export_stats.json")).unwrap(),
    )
    .unwrap();
    let cli_stats: Value = serde_json::from_str(
        &fs::read_to_string(cli_out.root().join("export_stats.json")).unwrap(),
    )
    .unwrap();

    assert_eq!(tauri_stats, cli_stats, "export_stats.json mismatch between Tauri and CLI");
    assert_eq!(
        tauri_res.bundle.stats.merged_samples,
        cli_stats["mergedSamples"].as_u64().unwrap() as usize
    );

    for fname in [
        "concepts_qa.jsonl",
        "recursive_dialogues.jsonl",
        "logic_reasoning.jsonl",
        "dataset_merged.jsonl",
    ] {
        let t_raw = fs::read_to_string(tauri_out.root().join(fname)).unwrap();
        let c_raw = fs::read_to_string(cli_out.root().join(fname)).unwrap();
        let t_lines: Vec<&str> = t_raw.lines().filter(|l| !l.trim().is_empty()).collect();
        let c_lines: Vec<&str> = c_raw.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(
            t_lines.len(),
            c_lines.len(),
            "line count mismatch for {fname}: tauri={} cli={}",
            t_lines.len(),
            c_lines.len()
        );
        for line in t_lines {
            let v: Value = serde_json::from_str(line).expect("valid jsonl line");
            let msgs = v["messages"].as_array().expect("messages array");
            assert!(msgs.len() >= 3);
            assert!(v["metadata"]["source_type"].is_string());
        }
    }
}
