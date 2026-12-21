pub mod dag;
pub mod diff;
pub mod error;
pub mod exporter;
pub mod git_api;
pub mod models;
pub mod parser;
pub mod seed;
pub mod storage;
pub mod validator;

pub use dag::{
    build_dag_report, get_redlink_term, get_subtree_node_ids, is_redlink_node_id,
    make_redlink_node_id,
};
pub use diff::compute_line_diff;
pub use error::{Result, WorldTreeError};
pub use exporter::{
    build_export_datasets, deterministic_shuffle, estimate_tokens, strip_brackets_for_natural_text,
    write_export_bundle,
};
pub use git_api::{
    AuthIdentity, DeviceCodeInfo, DeviceTokenPoll, GITEE_NO_DEVICE_FLOW_NOTICE, GitClientOptions,
    GitHostClient,
};
pub use models::*;
pub use parser::{
    extract_bracket_links, parse_concept_markdown, parse_logic_markdown,
    serialize_concept_markdown, serialize_logic_markdown, slugify_term, slugify_term_with_prefix,
};
pub use seed::{SEED_CONCEPT_FILES, SEED_LOGIC_FILES, load_embedded_seed_corpus};
pub use storage::{
    PersistedWorkspaceState, WorkspaceStore, load_corpus_from_dir, load_corpus_or_seed,
    resolve_corpus_dirs, sanitize_card_id, sanitize_rel_subdir,
};
pub use validator::{strip_quoted_spans, validate_corpus};
