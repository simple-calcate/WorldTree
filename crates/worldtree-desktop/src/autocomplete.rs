use worldtree_core::{ConceptCard, ConceptStatus, DagReport};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BracketTrigger {
    pub start_byte: usize,
    pub query: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    Anchor,
    Concept,
    RedLink,
}

impl SuggestionKind {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Anchor => "L0 锚点",
            Self::Concept => "已收录",
            Self::RedLink => "红链",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionItem {
    pub term: String,
    pub card_id: String,
    pub kind: SuggestionKind,
    pub depth: usize,
    pub summary: String,
}

pub fn clamp_char_boundary(text: &str, byte_idx: usize) -> usize {
    let mut idx = byte_idx.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub fn detect_bracket_trigger(text: &str, caret_byte_idx: usize) -> Option<BracketTrigger> {
    let caret = clamp_char_boundary(text, caret_byte_idx);
    let prefix = &text[..caret];
    let start_byte = prefix.rfind("[[")?;
    let after_open = &prefix[start_byte + 2..];
    if after_open.contains("]]") || after_open.contains('\n') || after_open.contains('\r') {
        return None;
    }
    Some(BracketTrigger {
        start_byte,
        query: after_open.to_string(),
    })
}

pub fn query_bracket_suggestions(
    concepts: &[ConceptCard],
    dag: &DagReport,
    exclude_id: Option<&str>,
    query: &str,
) -> Vec<SuggestionItem> {
    let clean_query = query.split('|').next().unwrap_or(query);
    let needle = clean_query.trim().to_lowercase();

    let mut ranked: Vec<(u8, usize, SuggestionItem)> = Vec::new();

    for card in concepts {
        if exclude_id.is_some_and(|ex| ex == card.id) {
            continue;
        }
        let depth = dag.nodes.get(&card.id).map(|n| n.depth).unwrap_or(0);
        let kind = match card.status {
            ConceptStatus::Anchor => SuggestionKind::Anchor,
            ConceptStatus::Active => SuggestionKind::Concept,
        };

        let rank = if needle.is_empty() {
            Some(1u8)
        } else {
            let title_lc = card.title.to_lowercase();
            let id_lc = card.id.to_lowercase();
            let alias_exact = card.aliases.iter().any(|a| a.to_lowercase() == needle);
            let alias_prefix = card
                .aliases
                .iter()
                .any(|a| a.to_lowercase().starts_with(&needle));
            let alias_contains = card.aliases.iter().any(|a| a.to_lowercase().contains(&needle));

            if title_lc == needle || id_lc == needle || alias_exact {
                Some(0)
            } else if title_lc.starts_with(&needle)
                || id_lc.starts_with(&needle)
                || alias_prefix
            {
                Some(1)
            } else if title_lc.contains(&needle)
                || id_lc.contains(&needle)
                || alias_contains
            {
                Some(2)
            } else {
                None
            }
        };

        if let Some(tier) = rank {
            let summary = if card.definition.trim().is_empty() {
                format!("L{depth} 概念")
            } else {
                truncate_chars(card.definition.trim(), 36)
            };
            ranked.push((
                tier,
                depth,
                SuggestionItem {
                    term: card.title.clone(),
                    card_id: card.id.clone(),
                    kind,
                    depth,
                    summary,
                },
            ));
        }
    }

    for red in &dag.red_links {
        let term_lc = red.term.to_lowercase();
        let rank = if needle.is_empty() {
            Some(2u8)
        } else if term_lc == needle {
            Some(0)
        } else if term_lc.starts_with(&needle) {
            Some(1)
        } else if term_lc.contains(&needle) {
            Some(2)
        } else {
            None
        };

        if let Some(tier) = rank {
            ranked.push((
                tier,
                usize::MAX / 2,
                SuggestionItem {
                    term: red.term.clone(),
                    card_id: red.node_id.clone(),
                    kind: SuggestionKind::RedLink,
                    depth: 0,
                    summary: format!("被引用 {} 次 · 待定义红链", red.citation_count),
                },
            ));
        }
    }

    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| {
                let kind_ord = |k: SuggestionKind| match k {
                    SuggestionKind::Anchor => 0,
                    SuggestionKind::Concept => 1,
                    SuggestionKind::RedLink => 2,
                };
                kind_ord(a.2.kind).cmp(&kind_ord(b.2.kind))
            })
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.term.cmp(&b.2.term))
    });

    ranked.into_iter().take(12).map(|(_, _, item)| item).collect()
}

pub fn apply_bracket_suggestion(
    text: &str,
    trigger_start: usize,
    caret_byte_idx: usize,
    term: &str,
) -> (String, usize) {
    let start = clamp_char_boundary(text, trigger_start);
    let mut end = clamp_char_boundary(text, caret_byte_idx).max(start);
    if text[end..].starts_with("]]") {
        end += 2;
    }
    let insertion = format!("[[{}]]", term.trim());
    let mut out = String::with_capacity(text.len() + insertion.len());
    out.push_str(&text[..start]);
    out.push_str(&insertion);
    let new_caret = out.len();
    out.push_str(&text[end..]);
    (out, new_caret)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = clean.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}
