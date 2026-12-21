use crate::error::{Result, WorldTreeError};
use crate::models::{
    BoundaryExample, ConceptCard, ConceptStatus, DialogueBranch, DialogueRole, DialogueTurn,
    DialogueType, ExampleKind, LogicCard, LogicType,
};
use regex::Regex;
use serde::Serialize;
use serde_norway::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

static BRACKET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\[\]]+)\]\]").expect("valid bracket regex"));
static ASCII_CLEAN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-z0-9_-]*[a-z0-9][a-z0-9_-]*$").expect("valid ascii clean regex")
});
static NON_TERM_CHAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^a-z0-9\u{4e00}-\u{9fa5}_-]+").expect("valid term char regex"));
static EDGE_UNDERSCORE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[_-]+|[_-]+$").expect("valid edge underscore regex"));
static HEADING2_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^##\s+(.+)$").expect("valid h2 regex"));
static HEADING3_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^###\s+(.+)$").expect("valid h3 regex"));
static DIALOGUE_TYPE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)type[:：]\s*([a-z_]+)").expect("valid dialogue type regex"));
static TURN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^-\s+\*\*(U|A)\*\*[:：]\s*(.*)$").expect("valid turn regex"));
static STEP_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+[\.、]\s*").expect("valid step num regex"));
static STEP_DASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-\s*").expect("valid step dash regex"));

pub fn extract_bracket_links(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for caps in BRACKET_RE.captures_iter(text) {
        let raw = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
        if raw.is_empty() {
            continue;
        }
        let term = raw.split('|').next().unwrap_or("").trim();
        if !term.is_empty() && seen.insert(term.to_string()) {
            result.push(term.to_string());
        }
    }
    result
}

pub fn slugify_term(term: &str) -> String {
    slugify_term_with_prefix(term, "")
}

pub fn slugify_term_with_prefix(term: &str, prefix: &str) -> String {
    let lower = term.trim().to_lowercase();
    let replaced = NON_TERM_CHAR_RE.replace_all(&lower, "_");
    let cleaned = EDGE_UNDERSCORE_RE.replace_all(&replaced, "").into_owned();

    if !cleaned.is_empty() && ASCII_CLEAN_RE.is_match(&cleaned) {
        return if prefix.is_empty() {
            cleaned
        } else {
            format!("{prefix}_{cleaned}")
        };
    }

    let trimmed = term.trim();
    let mapped = match trimmed {
        "感知" => Some("perception"),
        "记忆" => Some("memory"),
        "行动" => Some("action"),
        "反馈" => Some("feedback"),
        "目标" => Some("goal"),
        "规则" => Some("rule"),
        "信息" => Some("information"),
        "信号" => Some("signal"),
        "模型" => Some("model"),
        "推理" => Some("reasoning"),
        "判断" => Some("judgment"),
        "误差" => Some("error_margin"),
        "条件" => Some("condition"),
        "概率" => Some("probability"),
        "主体" => Some("agent"),
        "知识" => Some("knowledge"),
        "人" => Some("person"),
        "环境" => Some("environment"),
        "经验" => Some("experience"),
        "稳定" => Some("stability"),
        "利用" => Some("utilization"),
        "变化" => Some("change"),
        "边界" => Some("boundary"),
        _ => None,
    };

    if let Some(m) = mapped {
        return if prefix.is_empty() {
            m.to_string()
        } else {
            format!("{prefix}_{m}")
        };
    }

    let mut hash: u32 = 0;
    for unit in trimmed.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(unit));
    }
    let hex_full = format!("{hash:x}");
    let hex_short: String = hex_full.chars().take(6).collect();
    let base = format!("term_{hex_short}");
    if prefix.is_empty() {
        base
    } else {
        format!("{prefix}_{base}")
    }
}

fn fallback_id_from_filename(filename: Option<&str>, default_id: &str) -> String {
    let Some(name) = filename else {
        return default_id.to_string();
    };
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return default_id.to_string();
    }
    let stem = Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .unwrap_or("");
    if stem.is_empty() {
        default_id.to_string()
    } else {
        stem.to_string()
    }
}

fn escape_embedded_headings(text: &str, include_h3: bool) -> String {
    text.split('\n')
        .map(|line| {
            let trimmed_bs = line.trim_start_matches('\\');
            let is_h2 = trimmed_bs.starts_with("## ") || trimmed_bs.starts_with("##\t");
            let is_h3 = include_h3 && (trimmed_bs.starts_with("### ") || trimmed_bs.starts_with("###\t"));
            if is_h2 || is_h3 {
                format!("\\{line}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn unescape_embedded_headings(text: &str, include_h3: bool) -> String {
    text.split('\n')
        .map(|line| {
            if let Some(after_one) = line.strip_prefix('\\') {
                let trimmed_bs = after_one.trim_start_matches('\\');
                let is_h2 = trimmed_bs.starts_with("## ") || trimmed_bs.starts_with("##\t");
                let is_h3 =
                    include_h3 && (trimmed_bs.starts_with("### ") || trimmed_bs.starts_with("###\t"));
                if is_h2 || is_h3 {
                    return after_one.to_string();
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_frontmatter(markdown: &str) -> Result<(Option<serde_norway::Mapping>, String)> {
    let normalized = markdown
        .strip_prefix('\u{feff}')
        .unwrap_or(markdown)
        .replace("\r\n", "\n");
    if normalized == "---" {
        return Err(WorldTreeError::Parse(
            "YAML 头信息缺少闭合的 `---` 分隔线。".to_string(),
        ));
    }
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return Ok((None, normalized));
    };

    if rest == "---" {
        return Ok((Some(serde_norway::Mapping::new()), String::new()));
    }
    if let Some(body_after_empty) = rest.strip_prefix("---\n") {
        return Ok((Some(serde_norway::Mapping::new()), body_after_empty.to_string()));
    }

    let mut search_from = 0usize;
    let mut found: Option<(usize, usize)> = None;
    while let Some(pos) = rest[search_from..].find("\n---") {
        let abs_pos = search_from + pos;
        let after = &rest[abs_pos + 4..];
        if after.is_empty() {
            found = Some((abs_pos, abs_pos + 4));
            break;
        } else if after.starts_with('\n') {
            found = Some((abs_pos, abs_pos + 5));
            break;
        }
        search_from = abs_pos + 4;
    }

    let Some((yaml_end, body_start)) = found else {
        return Err(WorldTreeError::Parse(
            "YAML 头信息缺少闭合的 `---` 分隔线。".to_string(),
        ));
    };

    let yaml_str = &rest[..yaml_end];
    let body = rest[body_start..].to_string();
    if yaml_str.trim().is_empty() {
        return Ok((Some(serde_norway::Mapping::new()), body));
    }
    match serde_norway::from_str::<Value>(yaml_str) {
        Ok(Value::Mapping(map)) => Ok((Some(map), body)),
        Ok(_) => Err(WorldTreeError::Parse(
            "YAML 头信息必须为键值对映射结构。".to_string(),
        )),
        Err(err) => Err(WorldTreeError::Parse(format!("YAML 头信息格式有误：{err}"))),
    }
}

fn yaml_get_str(map: &Option<serde_norway::Mapping>, key: &str) -> Option<String> {
    let m = map.as_ref()?;
    let val = m.get(Value::String(key.to_string()))?;
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => None,
    }
}

fn yaml_get_str_list(map: &Option<serde_norway::Mapping>, key: &str) -> Vec<String> {
    let Some(m) = map.as_ref() else {
        return Vec::new();
    };
    let Some(Value::Sequence(seq)) = m.get(Value::String(key.to_string())) else {
        return Vec::new();
    };
    seq.iter()
        .filter_map(|item| match item {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn split_sections(body: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, String)> = Vec::new();
    let mut current_heading = String::new();
    let mut buffer: Vec<&str> = Vec::new();

    let flush = |heading: &str, buf: &[&str], out: &mut Vec<(String, String)>| {
        if !heading.is_empty() {
            let content = buf.join("\n").trim().to_string();
            if let Some(existing) = out.iter_mut().find(|(h, _)| h == heading) {
                existing.1 = content;
            } else {
                out.push((heading.to_string(), content));
            }
        }
    };

    for line in body.split('\n') {
        if let Some(caps) = HEADING2_RE.captures(line) {
            flush(&current_heading, &buffer, &mut sections);
            current_heading = caps
                .get(1)
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_default();
            buffer.clear();
        } else {
            buffer.push(line);
        }
    }
    flush(&current_heading, &buffer, &mut sections);
    sections
}

fn find_section(sections: &[(String, String)], keywords: &[&str]) -> String {
    for (heading, content) in sections {
        if keywords.iter().any(|kw| heading.contains(kw)) {
            return content.clone();
        }
    }
    String::new()
}

fn split_first_top_level_pipe(text: &str) -> (&str, Option<&str>) {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            depth += 1;
            i += 2;
            continue;
        }
        if depth > 0 && i + 1 < bytes.len() && bytes[i] == b']' && bytes[i + 1] == b']' {
            depth -= 1;
            i += 2;
            continue;
        }
        if depth == 0 && bytes[i] == b'|' {
            return (&text[..i], Some(&text[i + 1..]));
        }
        i += 1;
    }
    (text, None)
}

fn parse_examples(section_text: &str) -> Vec<BoundaryExample> {
    if section_text.is_empty() {
        return Vec::new();
    }
    let mut examples = Vec::new();
    for (index, line) in section_text.split('\n').enumerate() {
        let trimmed = line.trim();
        if !trimmed.starts_with('-') {
            continue;
        }
        let body = STEP_DASH_RE.replace(trimmed, "");
        let mut kind = ExampleKind::Negative;
        let rest: &str;

        if let Some(after_pos) = body.strip_prefix("[正例]") {
            kind = ExampleKind::Positive;
            rest = after_pos.trim_start();
        } else if let Some(after_neg) = body.strip_prefix("[反例]") {
            kind = ExampleKind::Negative;
            rest = after_neg.trim_start();
        } else {
            rest = body.as_ref();
        }

        let (raw_content, raw_reason_opt) = split_first_top_level_pipe(rest);
        let content = raw_content.trim().to_string();
        let raw_reason = raw_reason_opt.unwrap_or("").trim();
        let reason = raw_reason
            .strip_prefix("原因:")
            .or_else(|| raw_reason.strip_prefix("原因："))
            .unwrap_or(raw_reason)
            .trim()
            .to_string();

        if !content.is_empty() || !reason.is_empty() {
            let content_units = content.encode_utf16().count();
            examples.push(BoundaryExample {
                id: format!("ex_{index}_{}", content_units * 17 + index),
                kind,
                content,
                reason,
            });
        }
    }
    examples
}

fn parse_dialogues(section_text: &str) -> Vec<DialogueBranch> {
    if section_text.is_empty() {
        return Vec::new();
    }
    let mut branches: Vec<DialogueBranch> = Vec::new();
    let mut current: Option<DialogueBranch> = None;

    for (idx, line) in section_text.split('\n').enumerate() {
        let trimmed = line.trim();
        if let Some(caps) = HEADING3_RE.captures(trimmed) {
            if let Some(prev) = current.take() {
                branches.push(prev);
            }
            let raw_header = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
            let mut parts = raw_header.split('|').map(str::trim);
            let left_part = parts.next().unwrap_or("");
            let right_part = parts.next();

            let stripped_left = left_part
                .strip_prefix("分支:")
                .or_else(|| left_part.strip_prefix("分支："))
                .unwrap_or(left_part)
                .trim();
            let title = if stripped_left.is_empty() {
                "追问分支".to_string()
            } else {
                stripped_left.to_string()
            };

            let mut branch_type = DialogueType::BoundaryProbe;
            if let Some(rp) = right_part
                && let Some(tcaps) = DIALOGUE_TYPE_RE.captures(rp)
                && let Some(tmatch) = tcaps.get(1)
                && let Some(parsed) = DialogueType::from_str_lossy(tmatch.as_str())
            {
                branch_type = parsed;
            }

            current = Some(DialogueBranch {
                id: format!("br_{}_{idx}", branches.len()),
                title,
                branch_type,
                turns: Vec::new(),
            });
            continue;
        }

        if let Some(caps) = TURN_RE.captures(trimmed) {
            let branch = current.get_or_insert_with(|| DialogueBranch {
                id: format!("br_default_{idx}"),
                title: "默认追问".to_string(),
                branch_type: DialogueType::BoundaryProbe,
                turns: Vec::new(),
            });
            let role_tag = caps.get(1).map(|m| m.as_str()).unwrap_or("U");
            let role = if role_tag.eq_ignore_ascii_case("U") {
                DialogueRole::User
            } else {
                DialogueRole::Assistant
            };
            let raw_content = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let content = unescape_embedded_headings(raw_content, true);
            branch.turns.push(DialogueTurn {
                id: format!("turn_{}_{idx}", branch.turns.len()),
                role,
                content,
            });
        } else if let Some(branch) = current.as_mut()
            && !branch.turns.is_empty()
            && !trimmed.is_empty()
            && let Some(last) = branch.turns.last_mut()
        {
            last.content.push('\n');
            last.content.push_str(&unescape_embedded_headings(trimmed, true));
        }
    }

    if let Some(prev) = current.take() {
        branches.push(prev);
    }
    branches
}

pub fn parse_concept_markdown(markdown: &str, filename: Option<&str>) -> Result<ConceptCard> {
    let fallback_id = fallback_id_from_filename(filename, "untitled");
    let (meta, body) = split_frontmatter(markdown)?;
    let sections = split_sections(&body);

    let id = yaml_get_str(&meta, "id").unwrap_or(fallback_id);
    let title = yaml_get_str(&meta, "title").unwrap_or_else(|| id.clone());
    let status = match yaml_get_str(&meta, "status")
        .as_deref()
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("anchor") => ConceptStatus::Anchor,
        _ => ConceptStatus::Active,
    };
    let aliases = yaml_get_str_list(&meta, "aliases");

    let definition = unescape_embedded_headings(&find_section(&sections, &["直白定义", "定义"]), false);
    let raw_anchor = unescape_embedded_headings(&find_section(&sections, &["观测判据", "操作性判据"]), false);
    let trimmed_anchor = raw_anchor.trim();
    let anchor_criterion = if status != ConceptStatus::Anchor
        && !trimmed_anchor.contains('\n')
        && trimmed_anchor.starts_with('（')
        && trimmed_anchor.ends_with('）')
    {
        String::new()
    } else {
        raw_anchor
    };

    let examples = parse_examples(&find_section(&sections, &["边界与反例", "正反例", "边界"]));
    let dialogues = parse_dialogues(&find_section(&sections, &["追问与推演", "追问", "对话"]));

    Ok(ConceptCard {
        id,
        title,
        status,
        aliases,
        definition,
        anchor_criterion,
        examples,
        dialogues,
        raw_markdown: Some(markdown.replace("\r\n", "\n")),
    })
}

#[derive(Serialize)]
struct ConceptFrontmatter<'a> {
    id: String,
    title: &'a str,
    status: ConceptStatus,
    aliases: Vec<&'a str>,
}

fn clean_yaml_block<T: Serialize>(val: &T) -> String {
    let dumped = serde_norway::to_string(val).unwrap_or_default();
    let trimmed = dumped.trim();
    trimmed
        .strip_prefix("---\n")
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

pub fn serialize_concept_markdown(card: &ConceptCard) -> String {
    let id_str = if card.id.trim().is_empty() {
        slugify_term(&card.title)
    } else {
        card.id.trim().to_string()
    };
    let aliases: Vec<&str> = card
        .aliases
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .collect();
    let fm = ConceptFrontmatter {
        id: id_str,
        title: card.title.trim(),
        status: card.status,
        aliases,
    };
    let frontmatter = clean_yaml_block(&fm);

    let anchor_text = if !card.anchor_criterion.trim().is_empty() {
        card.anchor_criterion.trim()
    } else if card.status == ConceptStatus::Anchor {
        ""
    } else {
        "（活跃概念，向下拆解至观测锚点即可）"
    };

    let mut lines: Vec<String> = vec![
        "---".to_string(),
        frontmatter,
        "---".to_string(),
        String::new(),
        "## 直白定义".to_string(),
        escape_embedded_headings(card.definition.trim(), false),
        String::new(),
        "## 观测判据".to_string(),
        escape_embedded_headings(anchor_text, false),
        String::new(),
        "## 边界与反例".to_string(),
    ];

    for ex in &card.examples {
        let tag = match ex.kind {
            ExampleKind::Positive => "[正例]",
            ExampleKind::Negative => "[反例]",
        };
        let reason_part = if ex.reason.trim().is_empty() {
            String::new()
        } else {
            format!(" | 原因：{}", ex.reason.trim())
        };
        lines.push(format!("- {tag} {}{reason_part}", ex.content.trim()));
    }

    lines.push(String::new());
    lines.push("## 追问与推演".to_string());

    for branch in &card.dialogues {
        let br_title = if branch.title.trim().is_empty() {
            "未命名追问"
        } else {
            branch.title.trim()
        };
        lines.push(format!(
            "### 分支：{br_title} | type: {}",
            branch.branch_type.as_str()
        ));
        for turn in &branch.turns {
            let role_tag = match turn.role {
                DialogueRole::User => "U",
                DialogueRole::Assistant => "A",
            };
            let safe_content = escape_embedded_headings(turn.content.trim(), true);
            lines.push(format!("- **{role_tag}**: {safe_content}"));
        }
        lines.push(String::new());
    }

    let joined = lines.join("\n");
    format!("{}\n", joined.trim_end())
}

pub fn parse_logic_markdown(markdown: &str, filename: Option<&str>) -> Result<LogicCard> {
    let fallback_id = fallback_id_from_filename(filename, "logic_untitled");
    let (meta, body) = split_frontmatter(markdown)?;
    let sections = split_sections(&body);

    let id = yaml_get_str(&meta, "id").unwrap_or(fallback_id);
    let title = yaml_get_str(&meta, "title").unwrap_or_else(|| id.clone());
    let category = yaml_get_str(&meta, "category")
        .as_deref()
        .and_then(LogicType::from_str_lossy)
        .unwrap_or(LogicType::ConceptAxiomDeduction);
    let related_concepts = yaml_get_str_list(&meta, "related_concepts");

    let premise = unescape_embedded_headings(&find_section(&sections, &["题目与前提", "前提", "题目"]), false);
    let raw_steps = find_section(&sections, &["分步推导", "推导步骤", "推导"]);
    let steps = raw_steps
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let no_num = STEP_NUM_RE.replace(l, "");
            let no_dash = STEP_DASH_RE.replace(no_num.as_ref(), "");
            unescape_embedded_headings(no_dash.trim(), false)
        })
        .filter(|s| !s.is_empty())
        .collect();

    let conclusion = unescape_embedded_headings(&find_section(&sections, &["结论"]), false);

    Ok(LogicCard {
        id,
        title,
        category,
        related_concepts,
        premise,
        steps,
        conclusion,
        raw_markdown: Some(markdown.replace("\r\n", "\n")),
    })
}

#[derive(Serialize)]
struct LogicFrontmatter<'a> {
    id: String,
    title: &'a str,
    category: LogicType,
    related_concepts: Vec<&'a str>,
}

pub fn serialize_logic_markdown(card: &LogicCard) -> String {
    let id_str = if card.id.trim().is_empty() {
        slugify_term_with_prefix(&card.title, "logic")
    } else {
        card.id.trim().to_string()
    };
    let related: Vec<&str> = card
        .related_concepts
        .iter()
        .map(|c| c.trim())
        .filter(|c| !c.is_empty())
        .collect();
    let fm = LogicFrontmatter {
        id: id_str,
        title: card.title.trim(),
        category: card.category,
        related_concepts: related,
    };
    let frontmatter = clean_yaml_block(&fm);

    let mut lines: Vec<String> = vec![
        "---".to_string(),
        frontmatter,
        "---".to_string(),
        String::new(),
        "## 题目与前提".to_string(),
        escape_embedded_headings(card.premise.trim(), false),
        String::new(),
        "## 分步推导".to_string(),
    ];

    for (idx, step) in card.steps.iter().enumerate() {
        let cleaned = step.trim();
        if !cleaned.is_empty() {
            lines.push(format!("{}. {}", idx + 1, escape_embedded_headings(cleaned, false)));
        }
    }

    lines.push(String::new());
    lines.push("## 结论".to_string());
    lines.push(escape_embedded_headings(card.conclusion.trim(), false));

    let joined = lines.join("\n");
    format!("{}\n", joined.trim_end())
}
