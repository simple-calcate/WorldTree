use serde_json::Value;
use std::fs;
use std::process::Command;
use worldtree_core::dag::{build_dag_report, get_subtree_node_ids};
use worldtree_core::diff::compute_line_diff;
use worldtree_core::exporter::{build_export_datasets, write_export_bundle};
use worldtree_core::models::{
    BoundaryExample, ChatRole, ConceptCard, ConceptStatus, DialogueBranch, DialogueRole,
    DialogueTurn, DialogueType, DiffLineKind, ExampleKind, LogicCard, LogicType,
    ValidationSeverity,
};
use worldtree_core::parser::{
    extract_bracket_links, parse_concept_markdown, parse_logic_markdown, serialize_concept_markdown,
    serialize_logic_markdown, slugify_term,
};
use worldtree_core::seed::load_embedded_seed_corpus;
use worldtree_core::storage::WorkspaceStore;
use worldtree_core::validator::validate_corpus;
use worldtree_e2e::{fixtures_dir, repo_root, run_worldtree_cli, seed_corpus_dir, TempWorkspace};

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
                content: "不符合核心判据的对照样本".to_string(),
                reason: "缺少必要条件".to_string(),
            },
            BoundaryExample {
                id: format!("{id}_pos"),
                kind: ExampleKind::Positive,
                content: "满足全部核心判据的标准样本".to_string(),
                reason: "满足全部条件".to_string(),
            },
        ],
        dialogues: vec![],
        raw_markdown: None,
    }
}

// ============================================================================
// F1: Repo Bootstrap & Dependency Baseline (T1-F1-01..05)
// ============================================================================

#[test]
fn t1_f1_01_git_history_preserved() {
    let out = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(repo_root())
        .output()
        .expect("run git rev-list");
    assert!(out.status.success(), "git repository should be valid");
    let count: usize = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    assert!(count >= 1, "expected at least 1 commit in git history, got {count}");
}

#[test]
fn t1_f1_02_cargo_workspace_and_rustc_1100() {
    let rustc_out = Command::new("/usr/bin/rustc")
        .arg("--version")
        .output()
        .expect("run /usr/bin/rustc");
    assert!(rustc_out.status.success());
    let ver = String::from_utf8_lossy(&rustc_out.stdout);
    assert!(ver.contains("1.100"), "expected /usr/bin/rustc 1.100+, got {ver}");

    let cargo_toml = fs::read_to_string(repo_root().join("Cargo.toml")).expect("read root Cargo.toml");
    assert!(cargo_toml.contains("crates/worldtree-core"));
    assert!(cargo_toml.contains("crates/worldtree-cli"));
}

#[test]
fn t1_f1_03_no_libgit2_or_openssl_sys() {
    let root = repo_root();
    for crate_name in ["libgit2-sys", "git2", "openssl-sys"] {
        let out = Command::new("/usr/bin/cargo")
            .args(["tree", "-i", crate_name])
            .env("PATH", format!("/usr/bin:{}", std::env::var("PATH").unwrap_or_default()))
            .current_dir(&root)
            .output()
            .expect("run cargo tree");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !stdout.contains(crate_name) || !out.status.success(),
            "forbidden native dependency {crate_name} found in cargo tree:\n{stdout}\n{stderr}"
        );
    }
}

#[test]
fn t1_f1_04_package_json_and_lockfile_present() {
    let root = repo_root();
    assert!(root.join("package.json").exists(), "package.json missing");
    assert!(root.join("package-lock.json").exists(), "package-lock.json missing");
    assert!(root.join("tsconfig.json").exists(), "tsconfig.json missing");
    assert!(root.join("vite.config.ts").exists(), "vite.config.ts missing");
}

#[test]
fn t1_f1_05_seed_corpus_has_8_concepts_3_logic() {
    let seed = seed_corpus_dir();
    let concept_count = fs::read_dir(seed.join("concepts"))
        .expect("read seed concepts")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("md"))
        .count();
    let logic_count = fs::read_dir(seed.join("logic"))
        .expect("read seed logic")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("md"))
        .count();
    assert_eq!(concept_count, 8, "expected 8 seed concepts");
    assert_eq!(logic_count, 3, "expected 3 seed logic cards");
}

// ============================================================================
// F2: Markdown/YAML Parser & Serializer (T1-F2-01..05)
// ============================================================================

#[test]
fn t1_f2_01_parse_concept_card_statuses_aliases_sections() {
    let anchor_md = fs::read_to_string(seed_corpus_dir().join("concepts/change.md")).unwrap();
    let anchor = parse_concept_markdown(&anchor_md, Some("change")).expect("parse anchor concept");
    assert_eq!(anchor.id, "change");
    assert_eq!(anchor.title, "变化");
    assert_eq!(anchor.status, ConceptStatus::Anchor);
    assert!(anchor.aliases.contains(&"差异".to_string()));
    assert!(!anchor.anchor_criterion.trim().is_empty());
    assert_eq!(anchor.examples.len(), 2);

    let active_md = fs::read_to_string(seed_corpus_dir().join("concepts/knowledge.md")).unwrap();
    let active = parse_concept_markdown(&active_md, Some("knowledge")).expect("parse active concept");
    assert_eq!(active.status, ConceptStatus::Active);
}

#[test]
fn t1_f2_02_parse_all_four_dialogue_types() {
    let signal_md = fs::read_to_string(fixtures_dir().join("valid_extra/concepts/signal.md")).unwrap();
    let feedback_md = fs::read_to_string(fixtures_dir().join("valid_extra/concepts/feedback.md")).unwrap();
    let signal = parse_concept_markdown(&signal_md, Some("signal")).unwrap();
    let feedback = parse_concept_markdown(&feedback_md, Some("feedback")).unwrap();

    let mut types: Vec<DialogueType> = signal
        .dialogues
        .iter()
        .chain(feedback.dialogues.iter())
        .map(|d| d.branch_type)
        .collect();
    types.sort_by_key(|t| t.as_str());
    types.dedup();

    assert!(types.contains(&DialogueType::RecursiveUnpacking));
    assert!(types.contains(&DialogueType::BoundaryProbe));
    assert!(types.contains(&DialogueType::Disambiguation));
    assert!(types.contains(&DialogueType::DeLabeling));
}

#[test]
fn t1_f2_03_parse_all_five_logic_types() {
    let logic_dir = fixtures_dir().join("valid_extra/logic");
    let mut categories = Vec::new();
    for entry in fs::read_dir(&logic_dir).unwrap() {
        let path = entry.unwrap().path();
        let raw = fs::read_to_string(&path).unwrap();
        let stem = path.file_stem().and_then(|s| s.to_str());
        let card = parse_logic_markdown(&raw, stem).expect("parse extra logic card");
        assert!(!card.premise.trim().is_empty());
        assert!(card.steps.len() >= 2);
        assert!(!card.conclusion.trim().is_empty());
        categories.push(card.category);
    }
    assert!(categories.contains(&LogicType::Deduction));
    assert!(categories.contains(&LogicType::InductionAbduction));
    assert!(categories.contains(&LogicType::Causality));
    assert!(categories.contains(&LogicType::Fallacy));
    assert!(categories.contains(&LogicType::ConceptAxiomDeduction));
}

#[test]
fn t1_f2_04_roundtrip_serialize_parse_concept_and_logic() {
    let card = ConceptCard {
        id: "roundtrip_term".to_string(),
        title: "往返测试词条".to_string(),
        status: ConceptStatus::Active,
        aliases: vec!["别名一".to_string(), "别名二".to_string()],
        definition: "依赖 [[信号]] 与 [[变化]] 的可检验组合。".to_string(),
        anchor_criterion: "（活跃概念）".to_string(),
        examples: vec![
            BoundaryExample {
                id: "ex1".to_string(),
                kind: ExampleKind::Negative,
                content: "缺少输入信号".to_string(),
                reason: "无信号变化".to_string(),
            },
            BoundaryExample {
                id: "ex2".to_string(),
                kind: ExampleKind::Positive,
                content: "输入信号驱动输出变化".to_string(),
                reason: "满足依赖".to_string(),
            },
        ],
        dialogues: vec![DialogueBranch {
            id: "b1".to_string(),
            title: "边界验证".to_string(),
            branch_type: DialogueType::BoundaryProbe,
            turns: vec![
                DialogueTurn {
                    id: "t1".to_string(),
                    role: DialogueRole::User,
                    content: "如果信号为零怎么办？".to_string(),
                },
                DialogueTurn {
                    id: "t2".to_string(),
                    role: DialogueRole::Assistant,
                    content: "则不触发 [[变化]]。".to_string(),
                },
            ],
        }],
        raw_markdown: None,
    };
    let serialized = serialize_concept_markdown(&card);
    let reparsed = parse_concept_markdown(&serialized, Some("roundtrip_term")).unwrap();
    assert_eq!(reparsed.id, card.id);
    assert_eq!(reparsed.title, card.title);
    assert_eq!(reparsed.aliases, card.aliases);
    assert_eq!(reparsed.definition, card.definition);
    assert_eq!(reparsed.examples.len(), 2);
    assert_eq!(reparsed.dialogues.len(), 1);
    assert_eq!(reparsed.dialogues[0].turns.len(), 2);

    let logic = LogicCard {
        id: "logic_roundtrip".to_string(),
        title: "往返逻辑卡片".to_string(),
        category: LogicType::Deduction,
        related_concepts: vec!["signal".to_string(), "change".to_string()],
        premise: "假设 [[信号]] 已到达。".to_string(),
        steps: vec!["读取 [[信号]]。".to_string(), "检查 [[变化]]。".to_string()],
        conclusion: "确认输出已更新。".to_string(),
        raw_markdown: None,
    };
    let logic_md = serialize_logic_markdown(&logic);
    let logic_reparsed = parse_logic_markdown(&logic_md, Some("logic_roundtrip")).unwrap();
    assert_eq!(logic_reparsed.id, logic.id);
    assert_eq!(logic_reparsed.category, logic.category);
    assert_eq!(logic_reparsed.steps, logic.steps);
    assert_eq!(logic_reparsed.conclusion, logic.conclusion);
}

#[test]
fn t1_f2_05_extract_bracket_links_and_slugify_term() {
    let links = extract_bracket_links("依赖 [[信号]]、[[变化|状态变化]] 以及 [[信号]]。");
    assert!(links.contains(&"信号".to_string()));
    assert!(links.contains(&"变化".to_string()));
    assert_eq!(
        links.iter().filter(|s| s.as_str() == "信号").count(),
        1,
        "extract_bracket_links should deduplicate repeated terms"
    );

    let s1 = slugify_term("Causal Control 01");
    let s2 = slugify_term("Causal Control 01");
    assert_eq!(s1, s2);
    assert!(!s1.is_empty());
    assert!(!s1.contains(' '));
}

// ============================================================================
// F3: Dynamic DAG & Cycle Detection (T1-F3-01..05)
// ============================================================================

#[test]
fn t1_f3_01_resolve_links_by_id_title_and_aliases() {
    let mut base = make_concept("base_node", "基础词", ConceptStatus::Anchor, "纯观测基础词。", "读数大于0");
    base.aliases = vec!["别名基础".to_string()];
    let by_id = make_concept("n_id", "按ID引用", ConceptStatus::Active, "引用 [[base_node]]。", "");
    let by_title = make_concept("n_title", "按标题引用", ConceptStatus::Active, "引用 [[基础词]]。", "");
    let by_alias = make_concept("n_alias", "按别名引用", ConceptStatus::Active, "引用 [[别名基础]]。", "");

    let dag = build_dag_report(&[base, by_id, by_title, by_alias], &[]);
    assert!(dag.cycles.is_empty());
    assert_eq!(dag.nodes["n_id"].dependencies, vec!["base_node".to_string()]);
    assert_eq!(dag.nodes["n_title"].dependencies, vec!["base_node".to_string()]);
    assert_eq!(dag.nodes["n_alias"].dependencies, vec!["base_node".to_string()]);
}

#[test]
fn t1_f3_02_bottom_up_topological_depth() {
    let l0 = make_concept("l0", "零层锚点", ConceptStatus::Anchor, "锚点。", "可测");
    let l1 = make_concept("l1", "一层概念", ConceptStatus::Active, "依赖 [[零层锚点]]。", "");
    let l2 = make_concept("l2", "二层概念", ConceptStatus::Active, "依赖 [[一层概念]] 与 [[未定义红链]]。", "");

    let dag = build_dag_report(&[l0, l1, l2], &[]);
    assert_eq!(dag.nodes["l0"].depth, 0);
    assert_eq!(dag.nodes["l1"].depth, 1);
    assert_eq!(dag.nodes["l2"].depth, 2);
    assert_eq!(dag.max_depth, 2);
}

#[test]
fn t1_f3_03_red_link_pool_sorted_by_citation_desc() {
    let c1 = make_concept("c1", "词一", ConceptStatus::Active, "引用 [[高频红链]] 与 [[低频红链]]。", "");
    let c2 = make_concept("c2", "词二", ConceptStatus::Active, "再次引用 [[高频红链]]。", "");
    let logic = LogicCard {
        id: "l1".to_string(),
        title: "逻辑引用".to_string(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "前提包含 [[高频红链]]。".to_string(),
        steps: vec!["步骤1".to_string(), "步骤2".to_string()],
        conclusion: "结论".to_string(),
        raw_markdown: None,
    };

    let dag = build_dag_report(&[c1, c2], &[logic]);
    assert!(dag.red_links.len() >= 2);
    assert_eq!(dag.red_links[0].term, "高频红链");
    assert!(dag.red_links[0].citation_count > dag.red_links[1].citation_count);
}

#[test]
fn t1_f3_04_acyclic_dag_has_empty_cycles() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    assert!(dag.cycles.is_empty());
    assert!(dag.cyclic_node_ids.is_empty());
    assert!(dag.cyclic_edge_ids.is_empty());
}

#[test]
fn t1_f3_05_subtree_node_ids_depth_bounded() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let sub1 = get_subtree_node_ids(&dag, "knowledge", 1);
    let sub2 = get_subtree_node_ids(&dag, "knowledge", 2);
    assert!(sub1.contains("knowledge"));
    assert!(sub1.contains("experience"));
    assert!(sub2.len() >= sub1.len());
    assert!(sub2.contains("change") || sub2.contains("boundary"));
}

// ============================================================================
// F4: Structure & Style Validator (T1-F4-01..05)
// ============================================================================

#[test]
fn t1_f4_01_valid_corpus_produces_zero_errors() {
    let a = make_concept("a", "甲", ConceptStatus::Anchor, "甲的直白定义。", "测甲");
    let b = make_concept("b", "乙", ConceptStatus::Active, "依赖 [[甲]] 的直白定义。", "");
    let concepts = vec![a, b];
    let dag = build_dag_report(&concepts, &[]);
    let report = validate_corpus(&concepts, &[], &dag);
    assert_eq!(report.error_count, 0);
    assert!(report.can_submit);
}

#[test]
fn t1_f4_02_anchor_with_observable_criterion_passes() {
    let a = make_concept("anc", "观测点", ConceptStatus::Anchor, "基础可测物理量。", "使用游标卡尺读取长度");
    let dag = build_dag_report(&[a.clone()], &[]);
    let report = validate_corpus(&[a], &[], &dag);
    assert_eq!(report.error_count, 0);
}

#[test]
fn t1_f4_03_valid_logic_card_passes() {
    let logic = LogicCard {
        id: "l_ok".to_string(),
        title: "有效推导".to_string(),
        category: LogicType::Causality,
        related_concepts: vec![],
        premise: "固定环境变量 C 不变，改变输入 A。".to_string(),
        steps: vec!["测量基线 B0。".to_string(), "对比干预后 B1 差异。".to_string()],
        conclusion: "确认 A 对 B 的净效应。".to_string(),
        raw_markdown: None,
    };
    let dag = build_dag_report(&[], &[logic.clone()]);
    let report = validate_corpus(&[], &[logic], &dag);
    assert_eq!(report.error_count, 0);
}

#[test]
fn t1_f4_04_plain_language_passes_style_checks() {
    let c = make_concept("plain", "直白词条", ConceptStatus::Anchor, "在恒定气压下测量液体沸点。", "读取温度计示数");
    let dag = build_dag_report(&[c.clone()], &[]);
    let report = validate_corpus(&[c], &[], &dag);
    assert_eq!(report.warning_count, 0, "unexpected style warnings: {:?}", report.issues);
}

#[test]
fn t1_f4_05_validator_returns_chinese_diagnostics() {
    let mut bad = make_concept("bad", "坏词条", ConceptStatus::Anchor, "", "");
    bad.examples.clear();
    let dag = build_dag_report(&[bad.clone()], &[]);
    let report = validate_corpus(&[bad], &[], &dag);
    assert!(report.error_count > 0);
    assert!(!report.can_submit);
    for issue in &report.issues {
        if issue.severity == ValidationSeverity::Error {
            assert!(
                issue.message.chars().any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch)),
                "expected plain-Chinese error message, got: {}",
                issue.message
            );
        }
    }
}

// ============================================================================
// F5: Seed Corpus Verification (T1-F5-01..05)
// ============================================================================

#[test]
fn t1_f5_01_seed_8_concepts_load_and_parse() {
    let (concepts, _) = load_embedded_seed_corpus().unwrap();
    assert_eq!(concepts.len(), 8);
}

#[test]
fn t1_f5_02_seed_3_logic_load_and_parse() {
    let (_, logic) = load_embedded_seed_corpus().unwrap();
    assert_eq!(logic.len(), 3);
}

#[test]
fn t1_f5_03_seed_dag_depth_ge_3_and_acyclic() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    assert!(dag.cycles.is_empty());
    assert!(dag.max_depth >= 3, "expected seed max_depth >= 3, got {}", dag.max_depth);
}

#[test]
fn t1_f5_04_seed_red_links_include_perception_memory_action() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let terms: Vec<&str> = dag.red_links.iter().map(|r| r.term.as_str()).collect();
    assert!(terms.contains(&"感知"), "missing red-link 感知 in {terms:?}");
    assert!(terms.contains(&"记忆"), "missing red-link 记忆 in {terms:?}");
    assert!(terms.contains(&"行动"), "missing red-link 行动 in {terms:?}");
}

#[test]
fn t1_f5_05_seed_cli_validate_passes_and_exports_ge_28_samples() {
    let out_dir = TempWorkspace::blank_root();
    let seed = seed_corpus_dir();

    let val = run_worldtree_cli(&["validate", "--root", seed.to_str().unwrap()]);
    assert!(val.success, "seed validate failed:\n{}\n{}", val.stdout, val.stderr);

    let exp = run_worldtree_cli(&[
        "export",
        "--root",
        seed.to_str().unwrap(),
        "--out",
        out_dir.root().to_str().unwrap(),
    ]);
    assert!(exp.success, "seed export failed:\n{}\n{}", exp.stdout, exp.stderr);

    let merged = fs::read_to_string(out_dir.root().join("dataset_merged.jsonl")).unwrap();
    let line_count = merged.lines().filter(|l| !l.trim().is_empty()).count();
    assert!(line_count >= 28, "expected >= 28 merged JSONL samples, got {line_count}");
}

// ============================================================================
// F6: Local-First Cache & Draft Manager (T1-F6-01..05)
// ============================================================================

#[test]
fn t1_f6_01_load_workspace_and_seed_fallback() {
    let ws = TempWorkspace::from_seed();
    let store = WorkspaceStore::open(ws.root(), None).expect("open workspace store");
    assert_eq!(store.concepts().len(), 8);
    assert_eq!(store.logic_cards().len(), 3);

    let blank = TempWorkspace::blank_root();
    let fallback =
        WorkspaceStore::open(blank.root(), None).expect("open empty workspace with seed fallback");
    assert_eq!(fallback.concepts().len(), 8);
}

#[test]
fn t1_f6_02_save_new_and_edited_cards_to_state() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
    let new_card = make_concept("perception", "感知", ConceptStatus::Anchor, "接收外部物理刺激。", "传感器响应阈值");
    store
        .save_concept(None, new_card)
        .expect("save concept draft");
    assert!(store.concepts().iter().any(|c| c.id == "perception"));
    assert!(!store.compute_draft_changes().is_empty());
}

#[test]
fn t1_f6_03_drafts_persist_across_store_restart() {
    let ws = TempWorkspace::from_seed();
    {
        let mut store = WorkspaceStore::open(ws.root(), None).unwrap();
        let new_card = make_concept("memory", "记忆", ConceptStatus::Active, "持久保存状态 [[变化]]。", "");
        store.save_concept(None, new_card).unwrap();
    }
    let reloaded = WorkspaceStore::open(ws.root(), None).unwrap();
    assert!(
        reloaded.concepts().iter().any(|c| c.id == "memory"),
        "saved concept draft did not persist across WorkspaceStore reload"
    );
    assert!(
        reloaded
            .compute_draft_changes()
            .iter()
            .any(|d| d.card_id == "memory"),
        "draft diff record did not persist across WorkspaceStore reload"
    );
}

#[test]
fn t1_f6_04_compute_lcs_line_diff() {
    let before = "line1\nline2\nline3";
    let after = "line1\nline2_edited\nline3\nline4";
    let diff = compute_line_diff(before, after);
    assert!(diff.iter().any(|d| d.kind == DiffLineKind::Same && d.text == "line1"));
    assert!(diff.iter().any(|d| d.kind == DiffLineKind::Removed && d.text == "line2"));
    assert!(diff.iter().any(|d| d.kind == DiffLineKind::Added && d.text == "line2_edited"));
    assert!(diff.iter().any(|d| d.kind == DiffLineKind::Added && d.text == "line4"));
}

#[test]
fn t1_f6_05_revert_single_and_all_drafts() {
    let ws = TempWorkspace::from_seed();
    let mut store = WorkspaceStore::open(ws.root(), None).unwrap();

    let mut c1 = store.concepts().iter().find(|c| c.id == "knowledge").unwrap().clone();
    c1.definition = "临时修改内容一".to_string();
    store.save_concept(Some("knowledge"), c1).unwrap();

    let c2 = make_concept("action", "行动", ConceptStatus::Anchor, "对外界产生改变。", "位移变化");
    store.save_concept(None, c2).unwrap();
    assert_eq!(store.compute_draft_changes().len(), 2);

    store.revert_concept_draft("action").unwrap();
    assert_eq!(store.compute_draft_changes().len(), 1);
    assert!(!store.concepts().iter().any(|c| c.id == "action"));

    store.revert_all_drafts().unwrap();
    assert!(store.compute_draft_changes().is_empty());
}

// ============================================================================
// F8: JSONL Exporter & Standalone CLI (T1-F8-01..05)
// ============================================================================

#[test]
fn t1_f8_01_cli_validate_prints_chinese_and_exits_zero() {
    let seed = seed_corpus_dir();
    let out = run_worldtree_cli(&["validate", "--root", seed.to_str().unwrap()]);
    assert!(out.success, "validate failed: {}", out.stderr);
    let combined = format!("{}{}", out.stdout, out.stderr);
    assert!(
        combined.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
        "expected Chinese output from worldtree-cli validate, got: {combined}"
    );
}

#[test]
fn t1_f8_02_cli_stats_json_outputs_required_metrics() {
    let seed = seed_corpus_dir();
    let out = run_worldtree_cli(&["stats", "--root", seed.to_str().unwrap(), "--json"]);
    assert!(out.success, "stats --json failed: {}", out.stderr);
    let val: Value = serde_json::from_str(&out.stdout)
        .unwrap_or_else(|e| panic!("invalid JSON from stats --json: {e}\n{}", out.stdout));
    let obj = val.as_object().expect("stats JSON object");
    assert!(obj.contains_key("totalConcepts") || obj.contains_key("total_concepts"));
    assert!(obj.contains_key("maxDepth") || obj.contains_key("max_depth"));
    assert!(obj.contains_key("redLinkCount") || obj.contains_key("red_link_count"));
    assert!(obj.contains_key("estimatedTokens") || obj.contains_key("estimated_tokens"));
}

#[test]
fn t1_f8_03_cli_export_writes_4_jsonl_and_stats() {
    let out_dir = TempWorkspace::blank_root();
    let seed = seed_corpus_dir();
    let out = run_worldtree_cli(&[
        "export",
        "--root",
        seed.to_str().unwrap(),
        "--out",
        out_dir.root().to_str().unwrap(),
    ]);
    assert!(out.success, "export failed: {}", out.stderr);
    for fname in [
        "concepts_qa.jsonl",
        "recursive_dialogues.jsonl",
        "logic_reasoning.jsonl",
        "dataset_merged.jsonl",
        "export_stats.json",
    ] {
        assert!(out_dir.root().join(fname).exists(), "missing exported file {fname}");
    }
}

#[test]
fn t1_f8_04_exported_jsonl_lines_valid_messages_schema() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let val = validate_corpus(&concepts, &logic, &dag);
    let bundle = build_export_datasets(&concepts, &logic, &dag, &val);

    let out_dir = TempWorkspace::blank_root();
    write_export_bundle(&bundle, out_dir.root()).unwrap();

    for raw in [
        &bundle.concepts_qa_jsonl,
        &bundle.recursive_dialogues_jsonl,
        &bundle.logic_reasoning_jsonl,
        &bundle.dataset_merged_jsonl,
    ] {
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            let sample: worldtree_core::models::JsonlTrainingSample =
                serde_json::from_str(line).expect("parse JsonlTrainingSample");
            assert!(sample.messages.len() >= 2);
            assert!(sample.messages.iter().any(|m| m.role == ChatRole::User));
            assert!(sample.messages.iter().any(|m| m.role == ChatRole::Assistant));
        }
    }
}

#[test]
fn t1_f8_05_dataset_merged_deduplicated_and_deterministic() {
    let (concepts, logic) = load_embedded_seed_corpus().unwrap();
    let dag = build_dag_report(&concepts, &logic);
    let val = validate_corpus(&concepts, &logic, &dag);
    let b1 = build_export_datasets(&concepts, &logic, &dag, &val);
    let b2 = build_export_datasets(&concepts, &logic, &dag, &val);

    assert_eq!(b1.dataset_merged_jsonl, b2.dataset_merged_jsonl);
    let lines: Vec<&str> = b1
        .dataset_merged_jsonl
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let unique: std::collections::BTreeSet<&str> = lines.iter().copied().collect();
    assert_eq!(lines.len(), unique.len(), "dataset_merged.jsonl contains duplicate lines");
}
