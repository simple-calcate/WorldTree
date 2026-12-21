use crate::error::Result;
use crate::models::{
    CardType, ChatMessage, ChatRole, ConceptCard, ConceptStatus, DagReport, DialogueRole,
    ExampleKind, ExportDatasetBundle, ExportStats, JsonlMetadata, JsonlSourceType,
    JsonlTrainingSample, LogicCard, ValidationReport, ValidationSeverity,
};
use crate::parser::extract_bracket_links;
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

const SYSTEM_PROMPT_CONCEPT: &str = "你是一名严谨的认知概念分析助手。回答时保持直白、字面、操作性表述，避免空洞比喻与情绪化标签，严格依据概念定义、适用边界与可观测后果作答。";
const SYSTEM_PROMPT_LOGIC: &str = "你是一名严谨的逻辑推理助手。解题时必须严格依据已知前提与概念定义，显式展开分步推导过程，最后给出清晰结论。";

static STRIP_BRACKET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\[\]|]+)(?:\|([^\[\]]*))?\]\]").expect("valid strip regex"));

pub fn strip_brackets_for_natural_text(text: &str) -> String {
    STRIP_BRACKET_RE
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let target = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            let display = caps
                .get(2)
                .map(|m| m.as_str().trim())
                .filter(|d| !d.is_empty());
            display.unwrap_or(target).to_string()
        })
        .into_owned()
}

pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut cjk = 0usize;
    let mut other = 0usize;
    for unit in text.encode_utf16() {
        if (0x4e00..=0x9fff).contains(&unit) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    (cjk as f64 * 1.35 + other as f64 * 0.28).round() as usize
}

pub fn deterministic_shuffle<T>(items: &[T], seed: u32) -> Vec<T>
where
    T: Clone,
{
    let mut arr = items.to_vec();
    let mut state = seed;
    let mut next_rand = || -> f64 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state as f64) / (u32::MAX as f64)
    };
    if arr.len() > 1 {
        for i in (1..arr.len()).rev() {
            let j = (next_rand() * ((i + 1) as f64)).floor() as usize;
            arr.swap(i, j);
        }
    }
    arr
}

fn collect_blocking_cards(validation: &ValidationReport) -> HashSet<(CardType, &str)> {
    validation
        .issues
        .iter()
        .chain(validation.by_card_id.values().flatten())
        .filter(|i| i.severity == ValidationSeverity::Error)
        .map(|i| (i.card_type, i.card_id.as_str()))
        .collect()
}

fn to_jsonl(items: &[JsonlTrainingSample]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let joined = items
        .iter()
        .filter_map(|item| serde_json::to_string(item).ok())
        .collect::<Vec<_>>()
        .join("\n");
    if joined.is_empty() {
        String::new()
    } else {
        format!("{joined}\n")
    }
}

pub fn build_export_datasets(
    concepts: &[ConceptCard],
    logic_cards: &[LogicCard],
    dag_report: &DagReport,
    validation: &ValidationReport,
) -> ExportDatasetBundle {
    let blocking_cards = collect_blocking_cards(validation);
    let valid_concepts: Vec<&ConceptCard> = concepts
        .iter()
        .filter(|c| !blocking_cards.contains(&(CardType::Concept, c.id.as_str())))
        .collect();
    let valid_logic_cards: Vec<&LogicCard> = logic_cards
        .iter()
        .filter(|c| !blocking_cards.contains(&(CardType::Logic, c.id.as_str())))
        .collect();

    let mut qa_samples: Vec<JsonlTrainingSample> = Vec::new();
    let mut dialogue_samples: Vec<JsonlTrainingSample> = Vec::new();
    let mut logic_samples: Vec<JsonlTrainingSample> = Vec::new();
    let mut total_dialogue_turns = 0usize;

    for card in &valid_concepts {
        let clean_def = strip_brackets_for_natural_text(card.definition.trim());
        let deps = extract_bracket_links(&card.definition);
        let dep_line = if deps.is_empty() {
            String::new()
        } else {
            format!("\n\n依赖的底层概念：{}。", deps.join("、"))
        };
        let anchor_line =
            if card.status == ConceptStatus::Anchor && !card.anchor_criterion.trim().is_empty() {
                format!(
                    "\n\n可观测判据：{}",
                    strip_brackets_for_natural_text(card.anchor_criterion.trim())
                )
            } else {
                String::new()
            };

        let example_lines: Vec<String> = card
            .examples
            .iter()
            .filter(|ex| !ex.content.trim().is_empty())
            .map(|ex| {
                let tag = match ex.kind {
                    ExampleKind::Positive => "正例",
                    ExampleKind::Negative => "反例",
                };
                let reason = if ex.reason.trim().is_empty() {
                    String::new()
                } else {
                    format!(
                        "（原因：{}）",
                        strip_brackets_for_natural_text(ex.reason.trim())
                    )
                };
                format!(
                    "- {tag}：{}{reason}",
                    strip_brackets_for_natural_text(ex.content.trim())
                )
            })
            .collect();

        let boundary_block = if example_lines.is_empty() {
            String::new()
        } else {
            format!("\n\n边界与例证：\n{}", example_lines.join("\n"))
        };

        qa_samples.push(JsonlTrainingSample {
            messages: vec![
                ChatMessage {
                    role: ChatRole::System,
                    content: SYSTEM_PROMPT_CONCEPT.to_string(),
                },
                ChatMessage {
                    role: ChatRole::User,
                    content: format!(
                        "请用直白、无默认比喻的操作性语言定义「{}」，并说明它的适用边界。",
                        card.title
                    ),
                },
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: format!(
                        "{}是指：{clean_def}{dep_line}{anchor_line}{boundary_block}",
                        card.title
                    ),
                },
            ],
            metadata: JsonlMetadata {
                source_type: JsonlSourceType::ConceptQa,
                card_id: card.id.clone(),
                card_title: card.title.clone(),
                subtype: Some("definition_and_boundary".to_string()),
            },
        });

        if let Some(first_neg) = card
            .examples
            .iter()
            .find(|e| e.kind == ExampleKind::Negative && !e.content.trim().is_empty())
        {
            let reason_clause = if first_neg.reason.trim().is_empty() {
                "未能满足定义的核心构成条件。".to_string()
            } else {
                format!(
                    "的问题在于：{}。",
                    strip_brackets_for_natural_text(first_neg.reason.trim())
                )
            };
            qa_samples.push(JsonlTrainingSample {
                messages: vec![
                    ChatMessage {
                        role: ChatRole::System,
                        content: SYSTEM_PROMPT_CONCEPT.to_string(),
                    },
                    ChatMessage {
                        role: ChatRole::User,
                        content: format!(
                            "以下情况属于「{}」吗？请依据定义判定：「{}」",
                            card.title,
                            strip_brackets_for_natural_text(first_neg.content.trim())
                        ),
                    },
                    ChatMessage {
                        role: ChatRole::Assistant,
                        content: format!(
                            "不属于「{}」。按定义，「{}」是指：{clean_def}。该案例{reason_clause}",
                            card.title, card.title
                        ),
                    },
                ],
                metadata: JsonlMetadata {
                    source_type: JsonlSourceType::ConceptQa,
                    card_id: card.id.clone(),
                    card_title: card.title.clone(),
                    subtype: Some("counterexample_check".to_string()),
                },
            });
        }

        for branch in &card.dialogues {
            let valid_turns: Vec<_> = branch
                .turns
                .iter()
                .filter(|t| !t.content.trim().is_empty())
                .collect();
            if valid_turns.len() < 2 {
                continue;
            }
            total_dialogue_turns += valid_turns.len();

            let mut messages = Vec::with_capacity(1 + valid_turns.len());
            messages.push(ChatMessage {
                role: ChatRole::System,
                content: format!(
                    "{SYSTEM_PROMPT_CONCEPT} 当前围绕概念「{}」展开「{}」推演。",
                    card.title,
                    branch.branch_type.label()
                ),
            });
            for turn in valid_turns {
                messages.push(ChatMessage {
                    role: match turn.role {
                        DialogueRole::User => ChatRole::User,
                        DialogueRole::Assistant => ChatRole::Assistant,
                    },
                    content: strip_brackets_for_natural_text(turn.content.trim()),
                });
            }

            dialogue_samples.push(JsonlTrainingSample {
                messages,
                metadata: JsonlMetadata {
                    source_type: JsonlSourceType::RecursiveDialogue,
                    card_id: card.id.clone(),
                    card_title: card.title.clone(),
                    subtype: Some(branch.branch_type.as_str().to_string()),
                },
            });
        }
    }

    for l_card in &valid_logic_cards {
        let clean_premise = strip_brackets_for_natural_text(l_card.premise.trim());
        let formatted_steps = l_card
            .steps
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .enumerate()
            .map(|(idx, s)| format!("{}. {}", idx + 1, strip_brackets_for_natural_text(s)))
            .collect::<Vec<_>>()
            .join("\n");
        let clean_conclusion = strip_brackets_for_natural_text(l_card.conclusion.trim());

        logic_samples.push(JsonlTrainingSample {
            messages: vec![
                ChatMessage {
                    role: ChatRole::System,
                    content: format!(
                        "{SYSTEM_PROMPT_LOGIC} 本题类型：{}。",
                        l_card.category.label()
                    ),
                },
                ChatMessage {
                    role: ChatRole::User,
                    content: clean_premise,
                },
                ChatMessage {
                    role: ChatRole::Assistant,
                    content: format!("【分步推导】\n{formatted_steps}\n\n【结论】\n{clean_conclusion}"),
                },
            ],
            metadata: JsonlMetadata {
                source_type: JsonlSourceType::LogicReasoning,
                card_id: l_card.id.clone(),
                card_title: l_card.title.clone(),
                subtype: Some(l_card.category.as_str().to_string()),
            },
        });
    }

    let mut seen_messages = HashSet::new();
    let mut deduped: Vec<JsonlTrainingSample> = Vec::new();
    for sample in qa_samples
        .iter()
        .chain(dialogue_samples.iter())
        .chain(logic_samples.iter())
    {
        let key = serde_json::to_string(&sample.messages).unwrap_or_default();
        if seen_messages.insert(key) {
            deduped.push(sample.clone());
        }
    }

    let merged_list = deterministic_shuffle(&deduped, 20261129);

    let concepts_qa_jsonl = to_jsonl(&qa_samples);
    let recursive_dialogues_jsonl = to_jsonl(&dialogue_samples);
    let logic_reasoning_jsonl = to_jsonl(&logic_samples);
    let dataset_merged_jsonl = to_jsonl(&merged_list);

    let raw_text_for_tokens = merged_list
        .iter()
        .flat_map(|s| s.messages.iter().map(|m| m.content.as_str()))
        .collect::<Vec<_>>()
        .join("\n");

    ExportDatasetBundle {
        concepts_qa_jsonl,
        recursive_dialogues_jsonl,
        logic_reasoning_jsonl,
        dataset_merged_jsonl,
        stats: ExportStats {
            total_concepts: concepts.len(),
            valid_concepts: valid_concepts.len(),
            anchor_count: concepts
                .iter()
                .filter(|c| c.status == ConceptStatus::Anchor)
                .count(),
            max_depth: dag_report.max_depth,
            red_link_count: dag_report.red_links.len(),
            total_logic_cards: logic_cards.len(),
            valid_logic_cards: valid_logic_cards.len(),
            total_dialogue_turns,
            qa_samples: qa_samples.len(),
            dialogue_samples: dialogue_samples.len(),
            logic_samples: logic_samples.len(),
            merged_samples: merged_list.len(),
            estimated_tokens: estimate_tokens(&raw_text_for_tokens),
        },
    }
}

pub fn write_export_bundle(bundle: &ExportDatasetBundle, out_dir: &Path) -> Result<()> {
    fs::create_dir_all(out_dir)?;
    fs::write(out_dir.join("concepts_qa.jsonl"), &bundle.concepts_qa_jsonl)?;
    fs::write(
        out_dir.join("recursive_dialogues.jsonl"),
        &bundle.recursive_dialogues_jsonl,
    )?;
    fs::write(
        out_dir.join("logic_reasoning.jsonl"),
        &bundle.logic_reasoning_jsonl,
    )?;
    fs::write(
        out_dir.join("dataset_merged.jsonl"),
        &bundle.dataset_merged_jsonl,
    )?;
    let stats_json = serde_json::to_string_pretty(&bundle.stats)?;
    fs::write(out_dir.join("export_stats.json"), stats_json)?;
    Ok(())
}
