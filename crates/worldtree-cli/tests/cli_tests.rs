use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::tempdir;

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_worldtree-cli")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn cli_validate_stats_and_export_seed_corpus() {
    let root = repo_root();

    let val_out = Command::new(cli_bin())
        .args(["validate", "--root"])
        .arg(&root)
        .output()
        .expect("run validate");
    assert!(
        val_out.status.success(),
        "validate failed: {}",
        String::from_utf8_lossy(&val_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&val_out.stdout);
    assert!(stdout.contains("概念卡片: 8"));
    assert!(stdout.contains("最大拓扑深度: L3"));
    assert!(stdout.contains("0 个阻断错误"));

    let stats_out = Command::new(cli_bin())
        .args(["stats", "--root"])
        .arg(&root)
        .arg("--json")
        .output()
        .expect("run stats --json");
    assert!(stats_out.status.success());
    let stats_json: serde_json::Value =
        serde_json::from_slice(&stats_out.stdout).expect("valid stats json");
    assert_eq!(stats_json["totalConcepts"].as_u64(), Some(8));
    assert_eq!(stats_json["mergedSamples"].as_u64(), Some(28));
    assert_eq!(stats_json["estimatedTokens"].as_u64(), Some(9032));

    let tmp = tempdir().unwrap();
    let export_out = Command::new(cli_bin())
        .args(["export", "--root"])
        .arg(&root)
        .arg("--out")
        .arg(tmp.path())
        .output()
        .expect("run export");
    assert!(export_out.status.success());

    let qa = fs::read_to_string(tmp.path().join("concepts_qa.jsonl")).unwrap();
    let dlg = fs::read_to_string(tmp.path().join("recursive_dialogues.jsonl")).unwrap();
    let logic = fs::read_to_string(tmp.path().join("logic_reasoning.jsonl")).unwrap();
    let merged = fs::read_to_string(tmp.path().join("dataset_merged.jsonl")).unwrap();
    assert_eq!(qa.lines().count(), 16);
    assert_eq!(dlg.lines().count(), 9);
    assert_eq!(logic.lines().count(), 3);
    assert_eq!(merged.lines().count(), 28);
    assert!(tmp.path().join("export_stats.json").is_file());
}

#[test]
fn cli_validate_fails_on_cycle() {
    let tmp = tempdir().unwrap();
    let concepts_dir = tmp.path().join("concepts");
    fs::create_dir_all(&concepts_dir).unwrap();
    fs::write(
        concepts_dir.join("a.md"),
        "---\nid: a\ntitle: 甲\nstatus: active\naliases: []\n---\n\n## 直白定义\n依赖 [[乙]]。\n\n## 观测判据\n（活跃）\n\n## 边界与反例\n- [反例] 测试 | 原因：测试\n\n## 追问与推演\n",
    )
    .unwrap();
    fs::write(
        concepts_dir.join("b.md"),
        "---\nid: b\ntitle: 乙\nstatus: active\naliases: []\n---\n\n## 直白定义\n依赖 [[甲]]。\n\n## 观测判据\n（活跃）\n\n## 边界与反例\n- [反例] 测试 | 原因：测试\n\n## 追问与推演\n",
    )
    .unwrap();

    let out = Command::new(cli_bin())
        .args(["validate", "--root"])
        .arg(tmp.path())
        .output()
        .expect("run validate on cyclic corpus");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("甲 → 乙 → 甲"));
}
