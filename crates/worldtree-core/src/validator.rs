use crate::models::{
    CardType, ConceptCard, ConceptStatus, DagReport, ExampleKind, LogicCard, ValidationIssue,
    ValidationReport, ValidationSeverity,
};
use crate::parser::extract_bracket_links;
use regex::Regex;
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

static METAPHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"好比|就像|宛如|如同|仿佛|打个比方|犹如|犹如一座|可以说是一把")
        .expect("valid metaphor regex")
});

static BUZZWORD_RE_0: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"众所周知|显而易见|毋庸置疑|绝对正确|本质上就是|终极真理|万物之灵")
        .expect("valid buzzword 0 regex")
});

static BUZZWORD_RE_1: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"赋能|抓手|生态闭环|底层逻辑|顶层设计|反动|愚昧|高贵|低贱")
        .expect("valid buzzword 1 regex")
});

static QUOTED_SPAN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"“[^”]*”|「[^」]*」|『[^』]*』|"[^"]*""#).expect("valid quote strip regex")
});

pub fn strip_quoted_spans(text: &str) -> String {
    QUOTED_SPAN_RE.replace_all(text, " ").into_owned()
}

fn check_style_text(
    text: &str,
    strip_quotes: bool,
    card_type: CardType,
    card_id: &str,
    card_title: &str,
    field_tag: &str,
    metaphor_prefix: &str,
    buzzword_prefix: &str,
    push_issue: &mut impl FnMut(ValidationIssue),
) {
    if text.trim().is_empty() {
        return;
    }
    let inspected = if strip_quotes {
        strip_quoted_spans(text)
    } else {
        text.to_string()
    };

    for m in METAPHOR_RE.find_iter(&inspected) {
        let matched = m.as_str();
        push_issue(ValidationIssue {
            id: format!("{card_id}_style_metaphor_{field_tag}_{matched}"),
            card_type,
            card_id: card_id.to_string(),
            card_title: card_title.to_string(),
            severity: ValidationSeverity::Warning,
            code: "STYLE_METAPHOR".to_string(),
            message: format!("{metaphor_prefix}比喻性修辞用词「{matched}」。"),
            suggestion: Some(
                "内容红线要求无默认比喻，请改为直白、字面、功能性或操作性描述。".to_string(),
            ),
        });
    }

    for (idx, (re, label)) in [
        (&*BUZZWORD_RE_0, "空洞断言或宏大标签"),
        (&*BUZZWORD_RE_1, "情绪化标签或空洞黑话"),
    ]
    .into_iter()
    .enumerate()
    {
        for m in re.find_iter(&inspected) {
            let matched = m.as_str();
            push_issue(ValidationIssue {
                id: format!("{card_id}_style_buzzword_{field_tag}_{idx}_{matched}"),
                card_type,
                card_id: card_id.to_string(),
                card_title: card_title.to_string(),
                severity: ValidationSeverity::Warning,
                code: "STYLE_BUZZWORD".to_string(),
                message: format!("{buzzword_prefix}{label}「{matched}」。"),
                suggestion: Some(
                    "请剥离情绪化标签与空洞术语，只保留构成要素、作用机制与可观测后果。".to_string(),
                ),
            });
        }
    }
}

pub fn validate_corpus(
    concepts: &[ConceptCard],
    logic_cards: &[LogicCard],
    dag_report: &DagReport,
) -> ValidationReport {
    let mut issues: Vec<ValidationIssue> = Vec::new();
    let mut by_card_id: BTreeMap<String, Vec<ValidationIssue>> = BTreeMap::new();
    let mut seen_issue_ids: HashSet<String> = HashSet::new();

    let mut push_issue = |issue: ValidationIssue| {
        if !seen_issue_ids.insert(issue.id.clone()) {
            return;
        }
        by_card_id
            .entry(issue.card_id.clone())
            .or_default()
            .push(issue.clone());
        issues.push(issue);
    };

    let mut seen_concept_ids: HashSet<String> = HashSet::new();
    let mut seen_concept_titles: HashSet<String> = HashSet::new();

    for (c_idx, card) in concepts.iter().enumerate() {
        let issue_key = if card.id.trim().is_empty() {
            format!("__empty_concept_{c_idx}")
        } else {
            card.id.clone()
        };
        if card.id.trim().is_empty() {
            let title = if card.title.trim().is_empty() {
                "未命名概念".to_string()
            } else {
                card.title.clone()
            };
            push_issue(ValidationIssue {
                id: format!("{issue_key}_missing_id"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: title,
                severity: ValidationSeverity::Error,
                code: "MISSING_ID".to_string(),
                message: "概念卡片缺少文件标识（ID）。".to_string(),
                suggestion: Some("请填写英文或拼音下划线 ID（例如 knowledge）。".to_string()),
            });
        } else if !seen_concept_ids.insert(card.id.clone()) {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_dup_id"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "DUPLICATE_ID".to_string(),
                message: format!("概念 ID \"{}\" 与其他卡片重复。", card.id),
                suggestion: Some("请修改为唯一的英文标识，避免文件覆盖。".to_string()),
            });
        }

        let clean_title = card.title.trim();
        if clean_title.is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_missing_title"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.id.clone(),
                severity: ValidationSeverity::Error,
                code: "MISSING_TITLE".to_string(),
                message: "概念卡片缺少名称（标题）。".to_string(),
                suggestion: None,
            });
        } else if !seen_concept_titles.insert(clean_title.to_string()) {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_dup_title"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: clean_title.to_string(),
                severity: ValidationSeverity::Error,
                code: "DUPLICATE_TITLE".to_string(),
                message: format!("概念名称「{clean_title}」在语料库中已存在。"),
                suggestion: Some("请合并至已有卡片，或为该概念起更具区分度的名称。".to_string()),
            });
        }

        // 1. Plain definition required
        if card.definition.trim().is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_empty_def"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "EMPTY_DEFINITION".to_string(),
                message: "缺少必填的「直白定义」。".to_string(),
                suggestion: Some(
                    "请用字面、可操作语言描述构成要素与机制，并用 [[词条]] 标记依赖概念。"
                        .to_string(),
                ),
            });
        }

        // 2. Cycle check (FATAL ERROR)
        if dag_report.cyclic_node_ids.contains(&card.id) {
            for cyc in &dag_report.cycles {
                if cyc.node_ids.iter().any(|nid| nid == &card.id) {
                    push_issue(ValidationIssue {
                        id: format!("{issue_key}_cycle_{}", cyc.path_display),
                        card_type: CardType::Concept,
                        card_id: card.id.clone(),
                        card_title: card.title.clone(),
                        severity: ValidationSeverity::Error,
                        code: "CIRCULAR_DEPENDENCY".to_string(),
                        message: format!("检测到循环定义闭环：{}", cyc.path_display),
                        suggestion: Some(
                            "严禁互相循环定义。请移除形成闭环的 [[...]] 引用，改用更底层的无环概念或观测锚点。"
                                .to_string(),
                        ),
                    });
                }
            }
        }

        // 3. Anchor criterion required when status == Anchor
        if card.status == ConceptStatus::Anchor && card.anchor_criterion.trim().is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_missing_anchor_criterion"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "MISSING_ANCHOR_CRITERION".to_string(),
                message: "该概念已标记为「观测锚点」，必须填写可检验的操作性观测判据。".to_string(),
                suggestion: Some("请写明具体的观测动作、测量口径或二元核验方法。".to_string()),
            });
        }

        if card.status == ConceptStatus::Anchor
            && !extract_bracket_links(&card.definition).is_empty()
        {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_anchor_has_deps"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Warning,
                code: "ANCHOR_HAS_DEPENDENCIES".to_string(),
                message: "观测锚点通常不再依赖其他概念，当前定义中仍包含 [[...]] 依赖引用。"
                    .to_string(),
                suggestion: Some(
                    "若仍需依赖其他词条，建议状态切换为「活跃概念」以让系统自动计算深度。"
                        .to_string(),
                ),
            });
        }

        // 4. Mandatory boundary & counterexamples
        let valid_examples: Vec<_> = card
            .examples
            .iter()
            .filter(|ex| !ex.content.trim().is_empty())
            .collect();
        if valid_examples.is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_missing_boundary"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "MISSING_BOUNDARY".to_string(),
                message: "缺少「边界与反例」条目（至少需要 1 条正例或反例）。".to_string(),
                suggestion: Some(
                    "建议优先补充 1 条「反例」，明确指出什么情况不属于该概念及原因。".to_string(),
                ),
            });
        } else if !valid_examples
            .iter()
            .any(|ex| ex.kind == ExampleKind::Negative)
        {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_no_negative_example"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Warning,
                code: "NO_COUNTEREXAMPLE".to_string(),
                message: "当前仅包含正例，建议至少补充 1 条 [反例] 以划清适用边界。".to_string(),
                suggestion: None,
            });
        }

        // 5. Two-tier content style redlines across all concept fields
        // Tier 1 (strict): definition, anchor_criterion, positive examples (content + reason), negative example reasons
        check_style_text(
            &card.definition,
            false,
            CardType::Concept,
            &card.id,
            &card.title,
            "def",
            "直白定义中出现疑似",
            "定义或判据中出现疑似",
            &mut push_issue,
        );
        check_style_text(
            &card.anchor_criterion,
            false,
            CardType::Concept,
            &card.id,
            &card.title,
            "anchor",
            "观测判据中出现疑似",
            "定义或判据中出现疑似",
            &mut push_issue,
        );

        for (idx, ex) in card.examples.iter().enumerate() {
            match ex.kind {
                ExampleKind::Positive => {
                    check_style_text(
                        &ex.content,
                        false,
                        CardType::Concept,
                        &card.id,
                        &card.title,
                        &format!("ex_pos_c_{idx}"),
                        "例证中出现疑似",
                        "例证中出现疑似",
                        &mut push_issue,
                    );
                }
                ExampleKind::Negative => {
                    // Tier 2 (quote-stripped): negative example content may quote flawed claims
                    check_style_text(
                        &ex.content,
                        true,
                        CardType::Concept,
                        &card.id,
                        &card.title,
                        &format!("ex_neg_c_{idx}"),
                        "例证中出现疑似",
                        "例证中出现疑似",
                        &mut push_issue,
                    );
                }
            }
            // Reason must always be strict
            check_style_text(
                &ex.reason,
                false,
                CardType::Concept,
                &card.id,
                &card.title,
                &format!("ex_reason_{idx}"),
                "例证中出现疑似",
                "例证中出现疑似",
                &mut push_issue,
            );
        }

        // Tier 2 (quote-stripped): dialogues
        for (b_idx, branch) in card.dialogues.iter().enumerate() {
            for (t_idx, turn) in branch.turns.iter().enumerate() {
                check_style_text(
                    &turn.content,
                    true,
                    CardType::Concept,
                    &card.id,
                    &card.title,
                    &format!("dlg_{b_idx}_{t_idx}"),
                    "追问对话中出现疑似",
                    "追问对话中出现疑似",
                    &mut push_issue,
                );
            }
        }

        // 6. Newly introduced Red Links (Info)
        let def_links = extract_bracket_links(&card.definition);
        let unresolved: Vec<String> = def_links
            .into_iter()
            .filter(|t| !dag_report.term_to_node_id.contains_key(t))
            .collect();
        if !unresolved.is_empty() {
            let joined = unresolved
                .iter()
                .map(|t| format!("[[{t}]]"))
                .collect::<Vec<_>>()
                .join("、");
            push_issue(ValidationIssue {
                id: format!("{issue_key}_new_redlinks"),
                card_type: CardType::Concept,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                severity: ValidationSeverity::Info,
                code: "INTRODUCES_REDLINKS".to_string(),
                message: format!("引入了 {} 个待定义红链词条：{joined}", unresolved.len()),
                suggestion: Some(
                    "允许正常提交；这些词条将自动进入「红链任务池」供协作者认领完善。".to_string(),
                ),
            });
        }
    }

    // Validate Logic Cards
    let mut seen_logic_ids: HashSet<String> = HashSet::new();
    for (l_idx, l_card) in logic_cards.iter().enumerate() {
        let issue_key = if l_card.id.trim().is_empty() {
            format!("__empty_logic_{l_idx}")
        } else {
            l_card.id.clone()
        };
        if l_card.id.trim().is_empty() {
            let title = if l_card.title.trim().is_empty() {
                "未命名推理题".to_string()
            } else {
                l_card.title.clone()
            };
            push_issue(ValidationIssue {
                id: format!("{issue_key}_logic_missing_id"),
                card_type: CardType::Logic,
                card_id: l_card.id.clone(),
                card_title: title,
                severity: ValidationSeverity::Error,
                code: "LOGIC_MISSING_ID".to_string(),
                message: "逻辑推理卡片缺少唯一 ID。".to_string(),
                suggestion: None,
            });
        } else if !seen_logic_ids.insert(l_card.id.clone()) {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_logic_dup_id"),
                card_type: CardType::Logic,
                card_id: l_card.id.clone(),
                card_title: l_card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "LOGIC_DUPLICATE_ID".to_string(),
                message: format!("逻辑卡片 ID \"{}\" 重复。", l_card.id),
                suggestion: None,
            });
        }

        if l_card.premise.trim().is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_logic_empty_premise"),
                card_type: CardType::Logic,
                card_id: l_card.id.clone(),
                card_title: l_card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "LOGIC_EMPTY_PREMISE".to_string(),
                message: "缺少「题目与前提」内容。".to_string(),
                suggestion: None,
            });
        }

        let non_empty_steps = l_card.steps.iter().filter(|s| !s.trim().is_empty()).count();
        if non_empty_steps < 2 {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_logic_few_steps"),
                card_type: CardType::Logic,
                card_id: l_card.id.clone(),
                card_title: l_card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "LOGIC_INSUFFICIENT_STEPS".to_string(),
                message: "「分步推导」至少需要 2 个显式推理步骤，不可跳步直接给结论。".to_string(),
                suggestion: None,
            });
        }

        if l_card.conclusion.trim().is_empty() {
            push_issue(ValidationIssue {
                id: format!("{issue_key}_logic_empty_conclusion"),
                card_type: CardType::Logic,
                card_id: l_card.id.clone(),
                card_title: l_card.title.clone(),
                severity: ValidationSeverity::Error,
                code: "LOGIC_EMPTY_CONCLUSION".to_string(),
                message: "缺少最终「结论」。".to_string(),
                suggestion: None,
            });
        }

        // Two-tier style checks on logic cards:
        // Tier 2 (quote-stripped): premise
        check_style_text(
            &l_card.premise,
            true,
            CardType::Logic,
            &l_card.id,
            &l_card.title,
            "premise",
            "逻辑题目中出现疑似",
            "逻辑题目中出现疑似",
            &mut push_issue,
        );
        // Tier 1 (strict): steps & conclusion
        for (idx, step) in l_card.steps.iter().enumerate() {
            check_style_text(
                step,
                false,
                CardType::Logic,
                &l_card.id,
                &l_card.title,
                &format!("step_{idx}"),
                "逻辑推导中出现疑似",
                "逻辑推导中出现疑似",
                &mut push_issue,
            );
        }
        check_style_text(
            &l_card.conclusion,
            false,
            CardType::Logic,
            &l_card.id,
            &l_card.title,
            "conclusion",
            "逻辑推导中出现疑似",
            "逻辑推导中出现疑似",
            &mut push_issue,
        );
    }

    let error_count = issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Error)
        .count();
    let warning_count = issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Warning)
        .count();
    let info_count = issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Info)
        .count();

    ValidationReport {
        issues,
        by_card_id,
        error_count,
        warning_count,
        info_count,
        can_submit: error_count == 0 && dag_report.cycles.is_empty(),
    }
}
