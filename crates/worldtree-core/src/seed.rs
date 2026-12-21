use crate::error::Result;
use crate::models::{ConceptCard, LogicCard};
use crate::parser::{parse_concept_markdown, parse_logic_markdown};

pub const SEED_CONCEPT_FILES: &[(&str, &str)] = &[
    (
        "boundary",
        include_str!("../../../seed-corpus/concepts/boundary.md"),
    ),
    (
        "change",
        include_str!("../../../seed-corpus/concepts/change.md"),
    ),
    (
        "environment",
        include_str!("../../../seed-corpus/concepts/environment.md"),
    ),
    (
        "experience",
        include_str!("../../../seed-corpus/concepts/experience.md"),
    ),
    (
        "knowledge",
        include_str!("../../../seed-corpus/concepts/knowledge.md"),
    ),
    (
        "person",
        include_str!("../../../seed-corpus/concepts/person.md"),
    ),
    (
        "stability",
        include_str!("../../../seed-corpus/concepts/stability.md"),
    ),
    (
        "utilization",
        include_str!("../../../seed-corpus/concepts/utilization.md"),
    ),
];

pub const SEED_LOGIC_FILES: &[(&str, &str)] = &[
    (
        "logic_causal_control_variable",
        include_str!("../../../seed-corpus/logic/logic_causal_control_variable.md"),
    ),
    (
        "logic_circular_definition_fallacy",
        include_str!("../../../seed-corpus/logic/logic_circular_definition_fallacy.md"),
    ),
    (
        "logic_knowledge_desert",
        include_str!("../../../seed-corpus/logic/logic_knowledge_desert.md"),
    ),
];

pub fn load_embedded_seed_corpus() -> Result<(Vec<ConceptCard>, Vec<LogicCard>)> {
    let mut concepts = Vec::with_capacity(SEED_CONCEPT_FILES.len());
    for (stem, raw) in SEED_CONCEPT_FILES {
        concepts.push(parse_concept_markdown(raw, Some(stem))?);
    }
    let mut logic = Vec::with_capacity(SEED_LOGIC_FILES.len());
    for (stem, raw) in SEED_LOGIC_FILES {
        logic.push(parse_logic_markdown(raw, Some(stem))?);
    }
    Ok((concepts, logic))
}
