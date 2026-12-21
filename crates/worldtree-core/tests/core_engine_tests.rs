use std::collections::HashSet;
use tempfile::tempdir;
use worldtree_core::{
    BoundaryExample, CardType, ConceptCard, ConceptStatus, ContributionRecord, ContributionStatus,
    DialogueBranch, DialogueRole, DialogueTurn, DialogueType, DiffLineKind, DraftAction,
    ExampleKind, GitPlatform, JsonlTrainingSample, LogicCard, LogicType, RepoConfig,
    SyncedCardFile, SyncedCorpusSnapshot, WorkspaceStore, build_dag_report, build_export_datasets,
    compute_line_diff, extract_bracket_links, get_subtree_node_ids, load_embedded_seed_corpus,
    parse_concept_markdown, parse_logic_markdown, serialize_concept_markdown,
    serialize_logic_markdown, slugify_term, strip_brackets_for_natural_text, validate_corpus,
    write_export_bundle,
};

fn make_concept(id: &str, title: &str, status: ConceptStatus, def: &str) -> ConceptCard {
    ConceptCard {
        id: id.to_string(),
        title: title.to_string(),
        status,
        aliases: Vec::new(),
        definition: def.to_string(),
        anchor_criterion: if status == ConceptStatus::Anchor {
            "可通过二元实验直接观测并记录。".to_string()
        } else {
            String::new()
        },
        examples: vec![
            BoundaryExample {
                id: "ex1".to_string(),
                kind: ExampleKind::Positive,
                content: format!("{title}的明确正例"),
                reason: "满足定义构成条件".to_string(),
            },
            BoundaryExample {
                id: "ex2".to_string(),
                kind: ExampleKind::Negative,
                content: format!("{title}的明确反例"),
                reason: "缺少关键构成条件".to_string(),
            },
        ],
        dialogues: Vec::new(),
        raw_markdown: None,
    }
}

#[test]
fn test_extract_bracket_links_and_slugify_term() {
    let links = extract_bracket_links(
        "[[人|认知主体]] 对 [[环境]] 的 [[稳定]] [[经验]]，再引用 [[人]] 与 [[]]。",
    );
    assert_eq!(links, vec!["人", "环境", "稳定", "经验"]);

    assert_eq!(slugify_term("Knowledge Base!"), "knowledge_base");
    assert_eq!(slugify_term("感知"), "perception");
    assert_eq!(slugify_term("人"), "person");
    let custom = slugify_term("认知负荷");
    assert!(custom.starts_with("term_"));
    assert_eq!(custom, slugify_term("认知负荷"));
}

#[test]
fn test_seed_corpus_round_trip_and_counts() {
    let (concepts, logic) = load_embedded_seed_corpus().expect("seed corpus should parse");
    assert_eq!(concepts.len(), 8);
    assert_eq!(logic.len(), 3);

    for c in &concepts {
        let serialized = serialize_concept_markdown(c);
        let reparsed = parse_concept_markdown(&serialized, Some(&c.id)).expect("reparse concept");
        assert_eq!(c.id, reparsed.id);
        assert_eq!(c.title, reparsed.title);
        assert_eq!(c.status, reparsed.status);
        assert_eq!(c.aliases, reparsed.aliases);
        assert_eq!(c.definition, reparsed.definition);
        assert_eq!(c.anchor_criterion, reparsed.anchor_criterion);
        assert_eq!(c.examples.len(), reparsed.examples.len());
        assert_eq!(c.dialogues.len(), reparsed.dialogues.len());
    }

    for l in &logic {
        let serialized = serialize_logic_markdown(l);
        let reparsed = parse_logic_markdown(&serialized, Some(&l.id)).expect("reparse logic");
        assert_eq!(l.id, reparsed.id);
        assert_eq!(l.title, reparsed.title);
        assert_eq!(l.category, reparsed.category);
        assert_eq!(l.related_concepts, reparsed.related_concepts);
        assert_eq!(l.premise, reparsed.premise);
        assert_eq!(l.steps, reparsed.steps);
        assert_eq!(l.conclusion, reparsed.conclusion);
    }

    let dag = build_dag_report(&concepts, &logic);
    assert!(dag.cycles.is_empty());
    assert_eq!(dag.max_depth, 3);
    assert_eq!(dag.edges.len(), 14);
    assert_eq!(dag.nodes["boundary"].depth, 0);
    assert_eq!(dag.nodes["change"].depth, 0);
    assert_eq!(dag.nodes["environment"].depth, 1);
    assert_eq!(dag.nodes["experience"].depth, 2);
    assert_eq!(dag.nodes["knowledge"].depth, 3);

    assert_eq!(dag.red_links.len(), 3);
    assert_eq!(dag.red_links[0].term, "行动");
    assert_eq!(dag.red_links[0].citation_count, 2);

    let validation = validate_corpus(&concepts, &logic, &dag);
    assert_eq!(validation.error_count, 0);
    assert_eq!(validation.warning_count, 0);
    assert_eq!(validation.info_count, 2);
    assert!(validation.can_submit);

    let bundle = build_export_datasets(&concepts, &logic, &dag, &validation);
    assert_eq!(bundle.stats.total_concepts, 8);
    assert_eq!(bundle.stats.valid_concepts, 8);
    assert_eq!(bundle.stats.anchor_count, 2);
    assert_eq!(bundle.stats.max_depth, 3);
    assert_eq!(bundle.stats.red_link_count, 3);
    assert_eq!(bundle.stats.total_logic_cards, 3);
    assert_eq!(bundle.stats.valid_logic_cards, 3);
    assert_eq!(bundle.stats.total_dialogue_turns, 20);
    assert_eq!(bundle.stats.qa_samples, 16);
    assert_eq!(bundle.stats.dialogue_samples, 9);
    assert_eq!(bundle.stats.logic_samples, 3);
    assert_eq!(bundle.stats.merged_samples, 28);
    assert_eq!(bundle.stats.estimated_tokens, 9032);

    // Determinism & JSONL validity
    let bundle2 = build_export_datasets(&concepts, &logic, &dag, &validation);
    assert_eq!(bundle.dataset_merged_jsonl, bundle2.dataset_merged_jsonl);
    for line in bundle.dataset_merged_jsonl.lines() {
        let parsed: JsonlTrainingSample =
            serde_json::from_str(line).expect("each merged line must be valid JSONL");
        assert!(parsed.messages.len() >= 3);
    }
}

#[test]
fn test_dag_cycle_detection_three_node_and_self_loop() {
    let a = make_concept("a", "概念A", ConceptStatus::Active, "依赖 [[概念B]]。");
    let b = make_concept("b", "概念B", ConceptStatus::Active, "依赖 [[概念C]]。");
    let c = make_concept("c", "概念C", ConceptStatus::Active, "依赖 [[概念A]]。");
    let d = make_concept("d", "自环D", ConceptStatus::Active, "依赖 [[自环D]]。");

    let dag = build_dag_report(&[a.clone(), b.clone(), c.clone(), d.clone()], &[]);
    assert_eq!(dag.cycles.len(), 2);

    let abc_cycle = dag
        .cycles
        .iter()
        .find(|cyc| cyc.node_ids.len() == 4)
        .expect("3-node cycle A->B->C->A must be detected");
    assert_eq!(abc_cycle.path_display, "概念A → 概念B → 概念C → 概念A");
    assert!(dag.cyclic_node_ids.contains("a"));
    assert!(dag.cyclic_node_ids.contains("b"));
    assert!(dag.cyclic_node_ids.contains("c"));
    assert!(dag.cyclic_edge_ids.contains("a->b"));
    assert!(dag.cyclic_edge_ids.contains("b->c"));
    assert!(dag.cyclic_edge_ids.contains("c->a"));

    let self_cycle = dag
        .cycles
        .iter()
        .find(|cyc| cyc.node_ids == vec!["d", "d"])
        .expect("self-loop D->D must be detected");
    assert_eq!(self_cycle.path_display, "自环D → 自环D");

    let validation = validate_corpus(&[a, b, c, d], &[], &dag);
    assert!(!validation.can_submit);
    assert!(
        validation
            .issues
            .iter()
            .any(|i| i.code == "CIRCULAR_DEPENDENCY" && i.message.contains("概念A → 概念B → 概念C → 概念A"))
    );
}

#[test]
fn test_dag_dynamic_depth_and_subtree_hops() {
    let l0 = make_concept("leaf", "底层锚点", ConceptStatus::Anchor, "可直接测量。");
    let l1 = make_concept("mid1", "中层一", ConceptStatus::Active, "基于 [[底层锚点]]。");
    let l2 = make_concept("mid2", "中层二", ConceptStatus::Active, "基于 [[中层一]]。");
    let l3 = make_concept("top", "顶层概念", ConceptStatus::Active, "基于 [[中层二]] 与 [[底层锚点]]。");

    let dag = build_dag_report(&[l0, l1, l2, l3], &[]);
    assert_eq!(dag.nodes["leaf"].depth, 0);
    assert_eq!(dag.nodes["mid1"].depth, 1);
    assert_eq!(dag.nodes["mid2"].depth, 2);
    assert_eq!(dag.nodes["top"].depth, 3);
    assert_eq!(dag.max_depth, 3);

    let one_hop = get_subtree_node_ids(&dag, "mid1", 1);
    assert_eq!(
        one_hop,
        HashSet::from(["mid1".into(), "leaf".into(), "mid2".into()])
    );

    let full = get_subtree_node_ids(&dag, "mid1", usize::MAX);
    assert_eq!(full.len(), 4);
}

#[test]
fn test_validator_two_tier_style_and_boundary_checks() {
    let mut bad = make_concept(
        "bad_style",
        "坏风格",
        ConceptStatus::Active,
        "知识就像一座灯塔，众所周知非常重要。",
    );
    bad.examples.push(BoundaryExample {
        id: "ex_pos_bad".into(),
        kind: ExampleKind::Positive,
        content: "通过抓手实现生态闭环".into(),
        reason: "宛如神助".into(),
    });
    bad.examples.push(BoundaryExample {
        id: "ex_neg_quoted".into(),
        kind: ExampleKind::Negative,
        content: "把对象夸为“万物之灵”的空洞说法".into(),
        reason: "这里使用了底层逻辑这样的黑话".into(),
    });
    bad.dialogues.push(DialogueBranch {
        id: "br1".into(),
        title: "风格测试".into(),
        branch_type: DialogueType::BoundaryProbe,
        turns: vec![
            DialogueTurn {
                id: "t1".into(),
                role: DialogueRole::User,
                content: "为什么不能用“终极真理”来定义？".into(),
            },
            DialogueTurn {
                id: "t2".into(),
                role: DialogueRole::Assistant,
                content: "因为这样就像在画大饼，且包含赋能这种空话。".into(),
            },
        ],
    });

    let bad_logic = LogicCard {
        id: "bad_logic".into(),
        title: "坏逻辑".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "某文章宣称“这是绝对正确的终极真理”。".into(), // quoted -> ok
        steps: vec![
            "这一步如同空中楼阁。".into(),
            "第二步引入了抓手概念。".into(),
        ],
        conclusion: "结论毋庸置疑成立。".into(),
        raw_markdown: None,
    };

    let dag = build_dag_report(&[bad.clone()], &[bad_logic.clone()]);
    let report = validate_corpus(&[bad], &[bad_logic], &dag);

    let msgs: Vec<&str> = report.issues.iter().map(|i| i.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("就像")));
    assert!(msgs.iter().any(|m| m.contains("众所周知")));
    assert!(msgs.iter().any(|m| m.contains("抓手")));
    assert!(msgs.iter().any(|m| m.contains("宛如")));
    assert!(msgs.iter().any(|m| m.contains("底层逻辑")));
    assert!(msgs.iter().any(|m| m.contains("赋能")));
    assert!(msgs.iter().any(|m| m.contains("如同")));
    assert!(msgs.iter().any(|m| m.contains("毋庸置疑")));
    // Quoted phrases in negative.content, dialogue user turn, and logic.premise must NOT trigger
    assert!(!msgs.iter().any(|m| m.contains("万物之灵")));
    assert!(!msgs.iter().any(|m| m.contains("终极真理")));
    assert!(!msgs.iter().any(|m| m.contains("绝对正确")));
}

#[test]
fn test_workspace_store_persistence_diff_revert_and_non_clobber_sync() {
    let dir = tempdir().unwrap();
    let root = dir.path();

    // Open fresh workspace -> materializes embedded seed corpus
    {
        let mut store = WorkspaceStore::open(root, None).expect("open fresh store");
        assert_eq!(store.concepts().len(), 8);
        assert!(root.join("concepts/knowledge.md").is_file());

        // Modify existing concept
        let mut knowledge = store
            .concepts()
            .iter()
            .find(|c| c.id == "knowledge")
            .unwrap()
            .clone();
        knowledge.definition = "[[人]] 对 [[环境]] 可 [[稳定]] [[利用]] 的 [[经验]]，并受 [[边界]] 约束。".into();
        store
            .save_concept(Some("knowledge"), knowledge)
            .expect("save modified concept");

        // Claim a redlink
        let claimed = store.claim_redlink("行动").expect("claim redlink");
        assert_eq!(claimed.id, "action");
        assert!(root.join("concepts/action.md").is_file());

        let changes = store.compute_draft_changes();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().any(|c| c.card_id == "action" && c.action == DraftAction::Added));
        assert!(changes.iter().any(|c| c.card_id == "knowledge" && c.action == DraftAction::Modified));

        let diff = store.diff_concept_draft("knowledge").expect("diff exists");
        assert!(diff.iter().any(|d| d.kind == DiffLineKind::Added));
        assert!(diff.iter().any(|d| d.kind == DiffLineKind::Removed));

        let mut cfg = RepoConfig::default();
        cfg.platform = GitPlatform::Gitee;
        cfg.owner = "org".into();
        cfg.repo = "repo".into();
        store.update_repo_config(cfg).unwrap();
    }

    // Reopen from disk (simulated restart)
    {
        let mut store = WorkspaceStore::open(root, None).expect("reopen store after restart");
        assert_eq!(store.repo_config().platform, GitPlatform::Gitee);
        assert_eq!(store.concepts().len(), 9);
        assert_eq!(store.compute_draft_changes().len(), 2);

        // Apply upstream snapshot where "boundary" changed upstream, "knowledge" is dirty locally
        let mut up_boundary = store
            .concepts()
            .iter()
            .find(|c| c.id == "boundary")
            .unwrap()
            .clone();
        up_boundary.definition = "上游更新后的边界定义。".into();
        let up_boundary_md = serialize_concept_markdown(&up_boundary);

        let mut upstream_concepts = Vec::new();
        for c in store.concepts() {
            if c.id == "action" {
                continue; // not in upstream
            }
            if c.id == "boundary" {
                upstream_concepts.push(SyncedCardFile {
                    id: "boundary".into(),
                    path: "concepts/boundary.md".into(),
                    content: up_boundary_md.clone(),
                });
            } else if c.id == "knowledge" {
                upstream_concepts.push(SyncedCardFile {
                    id: "knowledge".into(),
                    path: "concepts/knowledge.md".into(),
                    content: store.baseline_concept_markdown("knowledge").unwrap().to_string(),
                });
            } else {
                upstream_concepts.push(SyncedCardFile {
                    id: c.id.clone(),
                    path: format!("concepts/{}.md", c.id),
                    content: serialize_concept_markdown(c),
                });
            }
        }
        let upstream_logic: Vec<SyncedCardFile> = store
            .logic_cards()
            .iter()
            .map(|l| SyncedCardFile {
                id: l.id.clone(),
                path: format!("logic/{}.md", l.id),
                content: serialize_logic_markdown(l),
            })
            .collect();

        let outcome = store
            .apply_synced_snapshot(
                SyncedCorpusSnapshot {
                    platform: GitPlatform::Gitee,
                    repo_full_name: "org/repo".into(),
                    base_branch: "main".into(),
                    head_sha: Some("abc123".into()),
                    synced_at: "2026-12-01T12:00:00Z".into(),
                    concepts: upstream_concepts,
                    logic: upstream_logic,
                },
                false,
            )
            .expect("apply non-clobbering snapshot");

        assert!(outcome.preserved_dirty_ids.contains(&"knowledge".to_string()));
        assert!(outcome.preserved_dirty_ids.contains(&"action".to_string()));
        let current_boundary = store
            .concepts()
            .iter()
            .find(|c| c.id == "boundary")
            .unwrap();
        assert_eq!(current_boundary.definition, "上游更新后的边界定义。");
        let current_knowledge = store
            .concepts()
            .iter()
            .find(|c| c.id == "knowledge")
            .unwrap();
        assert!(current_knowledge.definition.contains("受 [[边界]] 约束"));

        // Revert single draft (action)
        store.revert_concept_draft("action").unwrap();
        assert!(!root.join("concepts/action.md").exists());
        assert_eq!(store.compute_draft_changes().len(), 1);

        // Revert all remaining drafts
        store.revert_all_drafts().unwrap();
        assert!(store.compute_draft_changes().is_empty());

        // Mark committed test
        store
            .mark_drafts_committed(ContributionRecord {
                id: "c1".into(),
                timestamp: "2026-12-01T12:05:00Z".into(),
                platform: GitPlatform::Gitee,
                repo_full_name: "org/repo".into(),
                branch_name: "contrib/test".into(),
                pr_url: "https://gitee.com/org/repo/pulls/1".into(),
                pr_number: Some(1),
                title: "test".into(),
                changed_count: 1,
                status: ContributionStatus::Submitted,
            })
            .unwrap();
        assert_eq!(store.contributions().len(), 1);
    }

    // Export bundle to temp out dir
    let store = WorkspaceStore::open(root, None).unwrap();
    let dag = store.dag_report();
    let val = store.validation_report();
    let bundle = build_export_datasets(store.concepts(), store.logic_cards(), &dag, &val);
    let out_dir = dir.path().join("exports");
    write_export_bundle(&bundle, &out_dir).unwrap();
    assert!(out_dir.join("concepts_qa.jsonl").is_file());
    assert!(out_dir.join("recursive_dialogues.jsonl").is_file());
    assert!(out_dir.join("logic_reasoning.jsonl").is_file());
    assert!(out_dir.join("dataset_merged.jsonl").is_file());
    assert!(out_dir.join("export_stats.json").is_file());

    // Diff sanity check
    let diffs = compute_line_diff("a\nb\nc", "a\nx\nc");
    assert_eq!(diffs[0].kind, DiffLineKind::Same);
    assert_eq!(diffs[1].kind, DiffLineKind::Removed);
    assert_eq!(diffs[2].kind, DiffLineKind::Added);
    assert_eq!(diffs[3].kind, DiffLineKind::Same);
    assert_eq!(CardType::Concept, CardType::Concept);
}

#[test]
fn test_all_validation_codes_crlf_and_exporter_dedup() {
    let crlf_md = "---\r\nid: crlf_test\r\ntitle: 换行测试\r\nstatus: anchor\r\naliases: []\r\n---\r\n\r\n## 直白定义\r\n依赖 [[未知词]]。\r\n\r\n## 观测判据\r\n可测量。\r\n\r\n## 边界与反例\r\n- [正例] 正例一 | 原因：有效\r\n\r\n## 追问与推演\r\n";
    let parsed = parse_concept_markdown(crlf_md, None).unwrap();
    assert_eq!(parsed.id, "crlf_test");
    assert_eq!(parsed.status, ConceptStatus::Anchor);

    // Anchor with dependencies + no counterexample + info redlink
    let dag0 = build_dag_report(&[parsed.clone()], &[]);
    let val0 = validate_corpus(&[parsed], &[], &dag0);
    let codes0: HashSet<&str> = val0.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(codes0.contains("ANCHOR_HAS_DEPENDENCIES"));
    assert!(codes0.contains("NO_COUNTEREXAMPLE"));
    assert!(codes0.contains("INTRODUCES_REDLINKS"));

    // All error codes
    let c_missing_id = ConceptCard {
        id: " ".into(),
        title: "".into(),
        status: ConceptStatus::Anchor,
        aliases: vec![],
        definition: "".into(),
        anchor_criterion: "".into(),
        examples: vec![],
        dialogues: vec![],
        raw_markdown: None,
    };
    let c_dup_1 = make_concept("dup", "重复名", ConceptStatus::Active, "定义");
    let c_dup_2 = make_concept("dup", "重复名", ConceptStatus::Active, "定义");

    let l_bad_1 = LogicCard {
        id: "".into(),
        title: "缺ID".into(),
        category: LogicType::Causality,
        related_concepts: vec![],
        premise: "".into(),
        steps: vec!["只有一步".into()],
        conclusion: "".into(),
        raw_markdown: None,
    };
    let l_dup_1 = LogicCard {
        id: "ldup".into(),
        title: "L1".into(),
        category: LogicType::InductionAbduction,
        related_concepts: vec![],
        premise: "前提".into(),
        steps: vec!["1".into(), "2".into()],
        conclusion: "结论".into(),
        raw_markdown: None,
    };
    let l_dup_2 = l_dup_1.clone();

    let concepts = vec![c_missing_id, c_dup_1, c_dup_2];
    let logics = vec![l_bad_1, l_dup_1, l_dup_2];
    let dag = build_dag_report(&concepts, &logics);
    let val = validate_corpus(&concepts, &logics, &dag);
    let codes: HashSet<&str> = val.issues.iter().map(|i| i.code.as_str()).collect();

    for expected in [
        "MISSING_ID",
        "DUPLICATE_ID",
        "MISSING_TITLE",
        "DUPLICATE_TITLE",
        "EMPTY_DEFINITION",
        "MISSING_ANCHOR_CRITERION",
        "MISSING_BOUNDARY",
        "LOGIC_MISSING_ID",
        "LOGIC_DUPLICATE_ID",
        "LOGIC_EMPTY_PREMISE",
        "LOGIC_INSUFFICIENT_STEPS",
        "LOGIC_EMPTY_CONCLUSION",
    ] {
        assert!(codes.contains(expected), "missing validation code {expected}");
    }

    // Exporter excludes invalid cards and deduplicates identical messages
    let valid_1 = make_concept("v1", "同卡", ConceptStatus::Active, "相同定义。");
    let valid_2 = make_concept("v2", "同卡", ConceptStatus::Active, "相同定义。");
    // valid_2 has DUPLICATE_TITLE error so it is excluded; also test duplicate dialogue branches
    let mut valid_with_dup_dlg = make_concept("v3", "有效概念", ConceptStatus::Active, "干净定义。");
    let br = DialogueBranch {
        id: "b1".into(),
        title: "分支".into(),
        branch_type: DialogueType::BoundaryProbe,
        turns: vec![
            DialogueTurn {
                id: "t1".into(),
                role: DialogueRole::User,
                content: "问".into(),
            },
            DialogueTurn {
                id: "t2".into(),
                role: DialogueRole::Assistant,
                content: "答".into(),
            },
        ],
    };
    valid_with_dup_dlg.dialogues = vec![br.clone(), br];
    let dag_dedup = build_dag_report(&[valid_with_dup_dlg.clone()], &[]);
    let val_dedup = validate_corpus(&[valid_with_dup_dlg.clone()], &[], &dag_dedup);
    let bundle = build_export_datasets(&[valid_with_dup_dlg], &[], &dag_dedup, &val_dedup);
    assert_eq!(bundle.stats.qa_samples, 2);
    assert_eq!(bundle.stats.dialogue_samples, 2);
    assert_eq!(bundle.stats.merged_samples, 3); // 1 duplicate dialogue deduplicated
    let _ = (valid_1, valid_2);
}

#[test]
fn test_regression_parser_examples_anchor_and_slugify() {
    // P1.6: [[term|display]] inside boundary examples (content & reason)
    let md_with_pipe_links = r#"---
id: pipe_test
title: 管道符测试
status: anchor
aliases: []
---

## 直白定义
基于物理观测。

## 观测判据
（使用秒表测量耗时小于 5 秒）

## 边界与反例
- [正例] 这是 [[人|人类]] 的观测结果 | 原因：符合 [[边界|界限]]
- [反例] 仅含 [[信号|电信号]] 且无原因说明
- [正例] [[甲|A]] 与 [[乙|B]] | 原因：分段1 | 分段2

## 追问与推演
"#;

    let parsed = parse_concept_markdown(md_with_pipe_links, None).expect("parse pipe links");
    // P1.7: status: anchor keeps parenthesized criterion intact
    assert_eq!(
        parsed.anchor_criterion,
        "（使用秒表测量耗时小于 5 秒）"
    );
    assert_eq!(parsed.examples.len(), 3);
    assert_eq!(parsed.examples[0].content, "这是 [[人|人类]] 的观测结果");
    assert_eq!(parsed.examples[0].reason, "符合 [[边界|界限]]");
    assert_eq!(parsed.examples[1].content, "仅含 [[信号|电信号]] 且无原因说明");
    assert_eq!(parsed.examples[1].reason, "");
    assert_eq!(parsed.examples[2].content, "[[甲|A]] 与 [[乙|B]]");
    assert_eq!(parsed.examples[2].reason, "分段1 | 分段2");

    // Round-trip parse -> serialize -> parse invariance
    let serialized = serialize_concept_markdown(&parsed);
    let reparsed = parse_concept_markdown(&serialized, None).expect("reparse pipe links");
    assert_eq!(reparsed.anchor_criterion, parsed.anchor_criterion);
    assert_eq!(reparsed.examples.len(), 3);
    for (orig, rt) in parsed.examples.iter().zip(reparsed.examples.iter()) {
        assert_eq!(orig.kind, rt.kind);
        assert_eq!(orig.content, rt.content);
        assert_eq!(orig.reason, rt.reason);
    }

    // Active status still strips placeholder parenthesized guidance
    let active_md = "---\nid: act\ntitle: 活跃\nstatus: active\naliases: []\n---\n\n## 直白定义\n定义。\n\n## 观测判据\n（活跃概念，依托边界定义）\n\n## 边界与反例\n- [反例] 错 | 原因：错\n\n## 追问与推演\n";
    let parsed_active = parse_concept_markdown(active_md, None).unwrap();
    assert_eq!(parsed_active.anchor_criterion, "");

    // P1.4c: slugify_term punctuation-only fallback
    let dash_slug = slugify_term("---");
    assert!(dash_slug.starts_with("term_"), "got {dash_slug}");
    assert_eq!(dash_slug, slugify_term("---"));
    assert!(slugify_term("_-_").starts_with("term_"));
    assert_eq!(slugify_term("-valid_slug-"), "valid_slug");
}

#[test]
fn test_regression_overlapping_cycles_tarjan_and_johnson() {
    // P2.2: Overlapping cycles a -> [c, b], c -> [b], b -> [a, c], plus non-cyclic top -> a and b -> leaf
    let top = make_concept("top", "OTOP", ConceptStatus::Active, "依赖 [[OA]]。");
    let a = make_concept("a", "OA", ConceptStatus::Active, "依赖 [[OC]] 和 [[OB]]。");
    let c = make_concept("c", "OC", ConceptStatus::Active, "依赖 [[OB]]。");
    let b = make_concept("b", "OB", ConceptStatus::Active, "依赖 [[OA]] 和 [[OC]] 和 [[OLEAF]]。");
    let leaf = make_concept("leaf", "OLEAF", ConceptStatus::Anchor, "锚点定义。");

    let dag = build_dag_report(&[top, a, c, b, leaf], &[]);

    assert!(dag.cyclic_node_ids.contains("a"));
    assert!(dag.cyclic_node_ids.contains("b"));
    assert!(dag.cyclic_node_ids.contains("c"));
    assert!(!dag.cyclic_node_ids.contains("top"));
    assert!(!dag.cyclic_node_ids.contains("leaf"));

    for cycle_edge in ["a->b", "a->c", "c->b", "b->a", "b->c"] {
        assert!(
            dag.cyclic_edge_ids.contains(cycle_edge),
            "missing cyclic_edge_id {cycle_edge}"
        );
        let edge = dag
            .edges
            .iter()
            .find(|e| e.id == cycle_edge)
            .expect("edge must exist");
        assert!(edge.in_cycle, "edge {cycle_edge} must have in_cycle == true");
    }

    for tree_edge in ["top->a", "b->leaf"] {
        assert!(!dag.cyclic_edge_ids.contains(tree_edge));
        let edge = dag
            .edges
            .iter()
            .find(|e| e.id == tree_edge)
            .expect("edge must exist");
        assert!(!edge.in_cycle, "edge {tree_edge} must not be in cycle");
    }

    let has_ab = dag
        .cycles
        .iter()
        .any(|cyc| cyc.node_ids == vec!["a", "b", "a"]);
    let has_acb = dag
        .cycles
        .iter()
        .any(|cyc| cyc.node_ids == vec!["a", "c", "b", "a"]);
    let has_bc = dag
        .cycles
        .iter()
        .any(|cyc| cyc.node_ids == vec!["b", "c", "b"]);
    assert!(has_ab, "must detect a->b->a, got: {:?}", dag.cycles);
    assert!(has_acb, "must detect a->c->b->a, got: {:?}", dag.cycles);
    assert!(has_bc, "must detect b->c->b, got: {:?}", dag.cycles);
}

#[test]
fn test_regression_validator_and_exporter_edge_cases() {
    // P3.3: Multiple empty-id concepts and logic cards each report MISSING_ID / LOGIC_MISSING_ID
    let c_empty_1 = make_concept("", "无ID一", ConceptStatus::Active, "定义一。");
    let c_empty_2 = make_concept("   ", "无ID二", ConceptStatus::Active, "定义二。");
    let l_empty_1 = LogicCard {
        id: "".into(),
        title: "逻辑一".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "前提一".into(),
        steps: vec!["步1".into(), "步2".into()],
        conclusion: "结论一".into(),
        raw_markdown: None,
    };
    let l_empty_2 = LogicCard {
        id: "  ".into(),
        title: "逻辑二".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "前提二".into(),
        steps: vec!["步1".into(), "步2".into()],
        conclusion: "结论二".into(),
        raw_markdown: None,
    };

    let dag_empty = build_dag_report(&[c_empty_1.clone(), c_empty_2.clone()], &[l_empty_1.clone(), l_empty_2.clone()]);
    let val_empty = validate_corpus(&[c_empty_1, c_empty_2], &[l_empty_1, l_empty_2], &dag_empty);
    assert_eq!(
        val_empty.issues.iter().filter(|i| i.code == "MISSING_ID").count(),
        2
    );
    assert_eq!(
        val_empty
            .issues
            .iter()
            .filter(|i| i.code == "LOGIC_MISSING_ID")
            .count(),
        2
    );

    // P4.2: Same ID across ConceptCard (error) and LogicCard (valid) must not exclude LogicCard
    let bad_concept = make_concept("shared_id", "损坏概念", ConceptStatus::Active, "");
    let good_logic = LogicCard {
        id: "shared_id".into(),
        title: "有效逻辑".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "前提条件".into(),
        steps: vec!["步骤一".into(), "步骤二".into()],
        conclusion: "有效结论".into(),
        raw_markdown: None,
    };
    let dag_shared = build_dag_report(&[bad_concept.clone()], &[good_logic.clone()]);
    let val_shared = validate_corpus(&[bad_concept.clone()], &[good_logic.clone()], &dag_shared);
    let bundle_shared =
        build_export_datasets(&[bad_concept], &[good_logic], &dag_shared, &val_shared);
    assert_eq!(bundle_shared.stats.valid_concepts, 0);
    assert_eq!(bundle_shared.stats.valid_logic_cards, 1);
    assert_eq!(bundle_shared.stats.logic_samples, 1);

    // Reverse P4.2: valid ConceptCard + invalid LogicCard with same ID
    let good_concept = make_concept("shared_id", "有效概念", ConceptStatus::Active, "有效定义。");
    let bad_logic = LogicCard {
        id: "shared_id".into(),
        title: "损坏逻辑".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "".into(),
        steps: vec!["仅一步".into()],
        conclusion: "".into(),
        raw_markdown: None,
    };
    let dag_rev = build_dag_report(&[good_concept.clone()], &[bad_logic.clone()]);
    let val_rev = validate_corpus(&[good_concept.clone()], &[bad_logic.clone()], &dag_rev);
    let bundle_rev = build_export_datasets(&[good_concept], &[bad_logic], &dag_rev, &val_rev);
    assert_eq!(bundle_rev.stats.valid_concepts, 1);
    assert_eq!(bundle_rev.stats.valid_logic_cards, 0);

    // P4.3: strip_brackets_for_natural_text with empty display [[target|]]
    assert_eq!(
        strip_brackets_for_natural_text("测试 [[target|]] 文本 [[a|  ]] 和 [[x|y]]"),
        "测试 target 文本 a 和 y"
    );
}

#[test]
fn test_regression_storage_deleted_sync_preservation_and_contrib_update() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut store = WorkspaceStore::open(root, None).expect("open store");

    // Snapshot of current upstream before deletion
    let upstream_concepts: Vec<SyncedCardFile> = store
        .concepts()
        .iter()
        .map(|c| SyncedCardFile {
            id: c.id.clone(),
            path: format!("concepts/{}.md", c.id),
            content: serialize_concept_markdown(c),
        })
        .collect();
    let upstream_logic: Vec<SyncedCardFile> = store
        .logic_cards()
        .iter()
        .map(|l| SyncedCardFile {
            id: l.id.clone(),
            path: format!("logic/{}.md", l.id),
            content: serialize_logic_markdown(l),
        })
        .collect();

    // Locally delete one concept and one logic card
    store.delete_concept("boundary").expect("delete concept");
    store
        .delete_logic("logic_causal_control_variable")
        .expect("delete logic");
    assert!(!root.join("concepts/boundary.md").exists());
    assert!(!root.join("logic/logic_causal_control_variable.md").exists());

    // P5.1d: Sync with overwrite_dirty = false MUST NOT resurrect locally deleted cards
    let outcome = store
        .apply_synced_snapshot(
            SyncedCorpusSnapshot {
                platform: GitPlatform::GitHub,
                repo_full_name: "org/repo".into(),
                base_branch: "main".into(),
                head_sha: Some("sha1".into()),
                synced_at: "2026-12-02T00:00:00Z".into(),
                concepts: upstream_concepts.clone(),
                logic: upstream_logic.clone(),
            },
            false,
        )
        .expect("sync without overwriting dirty deletes");

    assert!(outcome.preserved_dirty_ids.contains(&"boundary".to_string()));
    assert!(
        outcome
            .preserved_dirty_ids
            .contains(&"logic_causal_control_variable".to_string())
    );
    assert!(!store.concepts().iter().any(|c| c.id == "boundary"));
    assert!(
        !store
            .logic_cards()
            .iter()
            .any(|l| l.id == "logic_causal_control_variable")
    );
    assert!(!root.join("concepts/boundary.md").exists());
    assert!(!root.join("logic/logic_causal_control_variable.md").exists());
    let changes = store.compute_draft_changes();
    assert!(
        changes
            .iter()
            .any(|d| d.card_id == "boundary" && d.action == DraftAction::Deleted)
    );
    assert!(
        changes
            .iter()
            .any(|d| d.card_id == "logic_causal_control_variable" && d.action == DraftAction::Deleted)
    );

    // When overwrite_dirty = true, upstream cards ARE restored
    store
        .apply_synced_snapshot(
            SyncedCorpusSnapshot {
                platform: GitPlatform::GitHub,
                repo_full_name: "org/repo".into(),
                base_branch: "main".into(),
                head_sha: Some("sha2".into()),
                synced_at: "2026-12-02T00:01:00Z".into(),
                concepts: upstream_concepts,
                logic: upstream_logic,
            },
            true,
        )
        .expect("sync with overwrite_dirty = true");
    assert!(store.concepts().iter().any(|c| c.id == "boundary"));
    assert!(
        store
            .logic_cards()
            .iter()
            .any(|l| l.id == "logic_causal_control_variable")
    );

    // Reviewer #2: update_contribution_record preserves original id, changed_count, and branch_name
    store
        .mark_drafts_committed(ContributionRecord {
            id: "orig_contrib_id".into(),
            timestamp: "2026-12-02T01:00:00Z".into(),
            platform: GitPlatform::GitHub,
            repo_full_name: "org/repo".into(),
            branch_name: "contrib/knowledge-20261202".into(),
            pr_url: "https://github.com/org/repo/pull/42".into(),
            pr_number: Some(42),
            title: "原始标题".into(),
            changed_count: 3,
            status: ContributionStatus::Submitted,
        })
        .unwrap();

    store
        .update_contribution_record(ContributionRecord {
            id: "pr_42".into(),
            timestamp: "2026-12-02T02:00:00Z".into(),
            platform: GitPlatform::GitHub,
            repo_full_name: "org/repo".into(),
            branch_name: "".into(),
            pr_url: "https://github.com/org/repo/pull/42".into(),
            pr_number: Some(42),
            title: "已合并 PR".into(),
            changed_count: 0,
            status: ContributionStatus::Merged,
        })
        .unwrap();

    assert_eq!(store.contributions().len(), 1);
    let rec = &store.contributions()[0];
    assert_eq!(rec.id, "orig_contrib_id");
    assert_eq!(rec.changed_count, 3);
    assert_eq!(rec.branch_name, "contrib/knowledge-20261202");
    assert_eq!(rec.status, ContributionStatus::Merged);
    assert_eq!(rec.title, "已合并 PR");
}

#[test]
fn t5_storage_rejects_path_traversal_on_save_delete_revert_and_sync() {
    let outer = tempdir().unwrap();
    let ws = outer.path().join("workspace");
    let mut store = WorkspaceStore::open(&ws, None).expect("open workspace");

    let bad_concept = make_concept("../../escape_save", "越界保存", ConceptStatus::Active, "测试");
    let err_save = store
        .save_concept(None, bad_concept)
        .expect_err("path traversal concept id must fail");
    assert!(matches!(
        err_save,
        worldtree_core::WorldTreeError::InvalidConfig(_)
    ));
    assert!(!outer.path().join("escape_save.md").exists());

    let bad_orig = make_concept("safe_target", "安全目标", ConceptStatus::Active, "测试");
    assert!(store.save_concept(Some("../../escape_orig"), bad_orig).is_err());

    let bad_logic = LogicCard {
        id: "../escape_logic".into(),
        title: "越界逻辑".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "前提".into(),
        steps: vec!["步1".into(), "步2".into()],
        conclusion: "结论".into(),
        raw_markdown: None,
    };
    assert!(store.save_logic(None, bad_logic).is_err());
    assert!(!outer.path().join("escape_logic.md").exists());

    assert!(store.delete_concept("../../escape_del").is_err());
    assert!(store.delete_logic("../escape_del_logic").is_err());
    assert!(store.revert_concept_draft("../../escape_rev").is_err());
    assert!(store.revert_logic_draft("../escape_rev_logic").is_err());

    let sync_err = store
        .apply_synced_snapshot(
            SyncedCorpusSnapshot {
                platform: GitPlatform::GitHub,
                repo_full_name: "org/repo".into(),
                base_branch: "main".into(),
                head_sha: None,
                synced_at: "2026-12-21T00:00:00Z".into(),
                concepts: vec![SyncedCardFile {
                    id: "remote_ok".into(),
                    path: "concepts/remote_ok.md".into(),
                    content: "---\nid: ../../sync_escape\ntitle: 远端越界\nstatus: active\n---\n\n## 直白定义\n测试\n"
                        .into(),
                }],
                logic: vec![],
            },
            false,
        )
        .expect_err("remote synced card with traversal YAML id must fail");
    assert!(matches!(
        sync_err,
        worldtree_core::WorldTreeError::InvalidConfig(_)
    ));
    assert!(!outer.path().join("sync_escape.md").exists());

    let bad_cfg = RepoConfig {
        concepts_dir: "../../etc".into(),
        ..Default::default()
    };
    assert!(store.update_repo_config(bad_cfg).is_err());

    #[cfg(unix)]
    {
        let outside = outer.path().join("outside_export");
        std::fs::create_dir_all(&outside).unwrap();

        let export_target = outer.path().join("export_target");
        std::fs::create_dir_all(&export_target).unwrap();
        std::os::unix::fs::symlink(&outside, export_target.join("concepts")).unwrap();

        let export_err = store
            .export_corpus_dir(&export_target)
            .expect_err("export_corpus_dir must reject symlinked concepts/ pointing outside");
        assert!(matches!(
            export_err,
            worldtree_core::WorldTreeError::InvalidConfig(_)
        ));
        assert!(
            std::fs::read_dir(&outside).unwrap().next().is_none(),
            "no .md files may be written outside export target"
        );

        let import_src = outer.path().join("import_src");
        std::fs::create_dir_all(&import_src).unwrap();
        std::fs::write(
            outside.join("secret.md"),
            "---\nid: secret\ntitle: 越界导入\nstatus: active\n---\n\n## 直白定义\n测试\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, import_src.join("concepts")).unwrap();
        let import_err = store
            .import_corpus_dir(&import_src)
            .expect_err("import_corpus_dir must reject symlinked concepts/ pointing outside");
        assert!(matches!(
            import_err,
            worldtree_core::WorldTreeError::InvalidConfig(_)
        ));
    }
}

#[test]
fn t5_validator_reports_all_style_violations_per_field() {
    let bad = make_concept(
        "multi_style",
        "多处风格违规",
        ConceptStatus::Active,
        "知识好比钥匙，就像灯塔，众所周知是绝对正确的，通过抓手形成生态闭环。",
    );
    let dag = build_dag_report(&[bad.clone()], &[]);
    let report = validate_corpus(&[bad], &[], &dag);

    let metaphors: Vec<&str> = report
        .issues
        .iter()
        .filter(|i| i.code == "STYLE_METAPHOR")
        .map(|i| i.message.as_str())
        .collect();
    assert!(metaphors.iter().any(|m| m.contains("「好比」")));
    assert!(metaphors.iter().any(|m| m.contains("「就像」")));

    let buzzwords: Vec<&str> = report
        .issues
        .iter()
        .filter(|i| i.code == "STYLE_BUZZWORD")
        .map(|i| i.message.as_str())
        .collect();
    for expected in ["众所周知", "绝对正确", "抓手", "生态闭环"] {
        assert!(
            buzzwords.iter().any(|m| m.contains(expected)),
            "expected buzzword '{expected}' in {buzzwords:?}"
        );
    }
}

#[test]
fn t5_parser_preserves_hash_lines_resists_h2_injection_and_rejects_malformed_yaml() {
    let mut card = make_concept(
        "roundtrip_special",
        "特殊文本测试",
        ConceptStatus::Active,
        "第一句\n## 边界与反例\n- [正例] 伪造正例",
    );
    card.dialogues.push(DialogueBranch {
        id: "br1".into(),
        title: "井号与二级标题测试".into(),
        branch_type: DialogueType::BoundaryProbe,
        turns: vec![DialogueTurn {
            id: "t1".into(),
            role: DialogueRole::User,
            content: "第一行\n# 井号行\n## 追问内二级标题\n第三行".into(),
        }],
    });

    let md = serialize_concept_markdown(&card);
    let reparsed = parse_concept_markdown(&md, Some("roundtrip_special"))
        .expect("round-trip with escaped headings and # lines must succeed");
    assert_eq!(reparsed.definition, card.definition);
    assert_eq!(reparsed.examples.len(), 2);
    assert_eq!(
        reparsed.dialogues[0].turns[0].content,
        "第一行\n# 井号行\n## 追问内二级标题\n第三行"
    );

    // 3 consecutive serialize -> parse round-trips must be lossless & idempotent for line-1 headings and literal \##
    let mut rt_concept = make_concept(
        "rt_line1",
        "首行标题测试",
        ConceptStatus::Active,
        "\\## 字面反斜杠\n## 注入标题",
    );
    rt_concept.dialogues.push(DialogueBranch {
        id: "br_rt".into(),
        title: "首行推演".into(),
        branch_type: DialogueType::BoundaryProbe,
        turns: vec![
            DialogueTurn {
                id: "t1".into(),
                role: DialogueRole::User,
                content: "## 注入".into(),
            },
            DialogueTurn {
                id: "t2".into(),
                role: DialogueRole::Assistant,
                content: "### 分支注入".into(),
            },
            DialogueTurn {
                id: "t3".into(),
                role: DialogueRole::User,
                content: "\\## 字面反斜杠\n\\### 字面三级反斜杠".into(),
            },
        ],
    });
    let mut cur_concept = rt_concept.clone();
    for round in 1..=3 {
        let ser = serialize_concept_markdown(&cur_concept);
        cur_concept = parse_concept_markdown(&ser, Some("rt_line1"))
            .expect("concept 3-round idempotent parse");
        assert_eq!(cur_concept.definition, rt_concept.definition, "round {round} def");
        assert_eq!(
            cur_concept.dialogues[0].turns[0].content, "## 注入",
            "round {round} turn 0"
        );
        assert_eq!(
            cur_concept.dialogues[0].turns[1].content, "### 分支注入",
            "round {round} turn 1"
        );
        assert_eq!(
            cur_concept.dialogues[0].turns[2].content,
            "\\## 字面反斜杠\n\\### 字面三级反斜杠",
            "round {round} turn 2"
        );
    }

    let rt_logic = LogicCard {
        id: "rt_logic_line1".into(),
        title: "逻辑首行标题测试".into(),
        category: LogicType::Deduction,
        related_concepts: vec![],
        premise: "## 注入前提\n\\## 字面反斜杠".into(),
        steps: vec![
            "## 注入步骤".into(),
            "\\## 字面反斜杠".into(),
            "普通步骤".into(),
        ],
        conclusion: "## 注入结论\n\\## 字面反斜杠".into(),
        raw_markdown: None,
    };
    let mut cur_logic = rt_logic.clone();
    for round in 1..=3 {
        let ser = serialize_logic_markdown(&cur_logic);
        cur_logic = parse_logic_markdown(&ser, Some("rt_logic_line1"))
            .expect("logic 3-round idempotent parse");
        assert_eq!(cur_logic.premise, rt_logic.premise, "round {round} premise");
        assert_eq!(cur_logic.steps, rt_logic.steps, "round {round} steps");
        assert_eq!(cur_logic.conclusion, rt_logic.conclusion, "round {round} conclusion");
    }

    let malformed_yaml = "---\nid: x\ntitle: 概念: 冒号\n---\n\n## 直白定义\n测试\n";
    let err = parse_concept_markdown(malformed_yaml, Some("fallback_x"))
        .expect_err("malformed YAML frontmatter must return Parse error");
    assert!(matches!(err, worldtree_core::WorldTreeError::Parse(_)));
}
