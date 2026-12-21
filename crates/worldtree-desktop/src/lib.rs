pub mod autocomplete;
pub mod config;
pub mod controller;
pub mod editor_sync;
pub mod graph_layout;
pub mod theme;
pub mod ui;

pub use autocomplete::{
    BracketTrigger, SuggestionItem, SuggestionKind, apply_bracket_suggestion,
    detect_bracket_trigger, query_bracket_suggestions,
};
pub use config::{
    DesktopConfig, GraphViewMode, LayoutDirection, ThemeVariant, default_workspace_dir,
    resolve_config_path, resolve_workspace_dir,
};
pub use controller::{DesktopAppController, SidebarTab, shared_tokio_runtime};
pub use editor_sync::{
    ConceptEditorBuffer, EditorMode, EditorTarget, LogicEditorBuffer, compute_live_preview,
    disambiguate_id, should_sync_text, validate_frontmatter_yaml,
};
pub use graph_layout::{
    GraphLayout, MAX_ZOOM, MIN_ZOOM, PositionedEdge, PositionedNode, ViewportState,
    compute_graph_layout, verify_no_node_overlap,
};
pub use theme::worldtree_light_palette;
pub use ui::{
    BrowserCommandSpec, build_open_browser_command, build_open_browser_command_for_os,
    validate_http_browser_url,
};
