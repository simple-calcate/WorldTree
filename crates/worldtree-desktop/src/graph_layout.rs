use crate::config::{GraphViewMode, LayoutDirection};
use std::collections::{BTreeMap, HashMap, HashSet};
use worldtree_core::{DagNode, DagNodeStatus, DagReport, get_subtree_node_ids};

pub const NODE_WIDTH: f32 = 204.0;
pub const NODE_HEIGHT: f32 = 108.0;
pub const LAYER_GAP: f32 = 88.0;
pub const NODE_GAP: f32 = 44.0;
pub const CANVAS_PADDING: f32 = 48.0;

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 2.5;

#[derive(Debug, Clone, PartialEq)]
pub struct PositionedNode {
    pub id: String,
    pub title: String,
    pub status: DagNodeStatus,
    pub is_red_link: bool,
    pub is_cyclic: bool,
    pub depth: usize,
    pub in_degree: usize,
    pub out_degree: usize,
    pub citation_count: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub is_focused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PositionedEdge {
    pub id: String,
    /// Prerequisite node id (foundation / target of `[[term]]`)
    pub from_id: String,
    /// Dependent node id (card that cites `from_id`)
    pub to_id: String,
    pub target_term: String,
    pub is_red_link: bool,
    pub is_cyclic: bool,
    pub from_x: f32,
    pub from_y: f32,
    pub to_x: f32,
    pub to_y: f32,
    pub ctrl_a_x: f32,
    pub ctrl_a_y: f32,
    pub ctrl_b_x: f32,
    pub ctrl_b_y: f32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphLayout {
    pub nodes: Vec<PositionedNode>,
    pub edges: Vec<PositionedEdge>,
    pub bounds_width: f32,
    pub bounds_height: f32,
    pub layer_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportState {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
        }
    }
}

impl ViewportState {
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.pan_x += dx;
        }
        if dy.is_finite() {
            self.pan_y += dy;
        }
    }

    pub fn set_zoom(&mut self, next_zoom: f32) {
        if next_zoom.is_finite() {
            self.zoom = next_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn zoom_by(&mut self, factor: f32, anchor_x: f32, anchor_y: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let old_zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (new_zoom - old_zoom).abs() < f32::EPSILON {
            return;
        }
        if anchor_x.is_finite() && anchor_y.is_finite() {
            let world_x = (anchor_x - self.pan_x) / old_zoom;
            let world_y = (anchor_y - self.pan_y) / old_zoom;
            self.pan_x = anchor_x - world_x * new_zoom;
            self.pan_y = anchor_y - world_y * new_zoom;
        }
        self.zoom = new_zoom;
    }

    pub fn reset(&mut self) {
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.zoom = 1.0;
    }

    pub fn fit_to_bounds(
        &mut self,
        bounds_w: f32,
        bounds_h: f32,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        if !bounds_w.is_finite()
            || !bounds_h.is_finite()
            || !viewport_w.is_finite()
            || !viewport_h.is_finite()
            || bounds_w <= 1.0
            || bounds_h <= 1.0
            || viewport_w <= 1.0
            || viewport_h <= 1.0
        {
            self.reset();
            return;
        }

        let margin = 32.0_f32;
        let avail_w = (viewport_w - margin * 2.0).max(64.0);
        let avail_h = (viewport_h - margin * 2.0).max(64.0);
        let scale_x = avail_w / bounds_w;
        let scale_y = avail_h / bounds_h;
        let next_zoom = scale_x.min(scale_y).clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom = next_zoom;
        self.pan_x = (viewport_w - bounds_w * next_zoom) * 0.5;
        self.pan_y = (viewport_h - bounds_h * next_zoom) * 0.5;
    }

    pub fn to_screen(&self, world_x: f32, world_y: f32) -> (f32, f32) {
        (world_x * self.zoom + self.pan_x, world_y * self.zoom + self.pan_y)
    }

    pub fn to_world(&self, screen_x: f32, screen_y: f32) -> (f32, f32) {
        let z = if self.zoom.abs() < f32::EPSILON {
            1.0
        } else {
            self.zoom
        };
        ((screen_x - self.pan_x) / z, (screen_y - self.pan_y) / z)
    }
}

pub fn compute_graph_layout(
    dag: &DagReport,
    mode: GraphViewMode,
    focus_id: Option<&str>,
    hops: usize,
    direction: LayoutDirection,
) -> GraphLayout {
    if dag.nodes.is_empty() {
        return GraphLayout::default();
    }

    let visible_ids: HashSet<String> = match mode {
        GraphViewMode::GlobalTopology => dag.nodes.keys().cloned().collect(),
        GraphViewMode::Subtree => {
            let effective_focus = focus_id
                .filter(|id| dag.nodes.contains_key(*id))
                .map(str::to_string)
                .or_else(|| pick_default_focus_id(dag));
            match effective_focus {
                Some(ref fid) => get_subtree_node_ids(dag, fid, hops.clamp(1, 8)),
                None => dag.nodes.keys().cloned().collect(),
            }
        }
        GraphViewMode::RedLinkPool => {
            let mut ids = HashSet::new();
            for red in &dag.red_links {
                ids.insert(red.node_id.clone());
                for c in &red.cited_by_concepts {
                    ids.insert(c.id.clone());
                }
            }
            if ids.is_empty() {
                dag.nodes.keys().cloned().collect()
            } else {
                ids
            }
        }
    };

    if visible_ids.is_empty() {
        return GraphLayout::default();
    }

    // Group visible nodes by topological layer.
    // Note: Red-link nodes stay on layer 0 unless we place them cleanly beside layer 0;
    // in Sugiyama layering, depth 0 holds L0 anchors + red-links without overlap.
    let mut layers_map: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for id in &visible_ids {
        if let Some(node) = dag.nodes.get(id) {
            layers_map.entry(node.depth).or_default().push(id.clone());
        }
    }

    // Initial deterministic order inside each layer.
    for ids in layers_map.values_mut() {
        ids.sort_by(|a, b| {
            let na = &dag.nodes[a];
            let nb = &dag.nodes[b];
            node_sort_rank(na)
                .cmp(&node_sort_rank(nb))
                .then_with(|| nb.citation_count.cmp(&na.citation_count))
                .then_with(|| a.cmp(b))
        });
    }

    let layer_keys: Vec<usize> = layers_map.keys().copied().collect();
    let mut layers: Vec<Vec<String>> = layer_keys
        .iter()
        .map(|k| layers_map.remove(k).unwrap_or_default())
        .collect();

    // Barycenter crossing minimization (4 forward+backward sweeps).
    if layers.len() > 1 {
        for _ in 0..4 {
            for li in 1..layers.len() {
                let prev_pos: HashMap<String, usize> = layers[li - 1]
                    .iter()
                    .enumerate()
                    .map(|(idx, id)| (id.clone(), idx))
                    .collect();
                reorder_layer_by_barycenter(&mut layers[li], &prev_pos, dag, true);
            }
            for li in (0..layers.len() - 1).rev() {
                let next_pos: HashMap<String, usize> = layers[li + 1]
                    .iter()
                    .enumerate()
                    .map(|(idx, id)| (id.clone(), idx))
                    .collect();
                reorder_layer_by_barycenter(&mut layers[li], &next_pos, dag, false);
            }
        }
    }

    let max_nodes_in_layer = layers.iter().map(|l| l.len()).max().unwrap_or(1);
    let layer_count = layers.len();

    let mut pos_by_id: HashMap<String, (f32, f32)> = HashMap::new();
    let mut max_x = 0.0_f32;
    let mut max_y = 0.0_f32;

    match direction {
        LayoutDirection::LeftToRight => {
            let total_cross_span = (max_nodes_in_layer as f32) * NODE_HEIGHT
                + ((max_nodes_in_layer.saturating_sub(1)) as f32) * NODE_GAP;
            for (li, layer) in layers.iter().enumerate() {
                let x = CANVAS_PADDING + (li as f32) * (NODE_WIDTH + LAYER_GAP);
                let layer_span = (layer.len() as f32) * NODE_HEIGHT
                    + ((layer.len().saturating_sub(1)) as f32) * NODE_GAP;
                let y_offset = (total_cross_span - layer_span) * 0.5;
                for (ni, id) in layer.iter().enumerate() {
                    let y = CANVAS_PADDING
                        + y_offset
                        + (ni as f32) * (NODE_HEIGHT + NODE_GAP);
                    pos_by_id.insert(id.clone(), (x, y));
                    max_x = max_x.max(x + NODE_WIDTH);
                    max_y = max_y.max(y + NODE_HEIGHT);
                }
            }
        }
        LayoutDirection::TopToBottom | LayoutDirection::BottomToTop => {
            let total_cross_span = (max_nodes_in_layer as f32) * NODE_WIDTH
                + ((max_nodes_in_layer.saturating_sub(1)) as f32) * NODE_GAP;
            for (li, layer) in layers.iter().enumerate() {
                let visual_layer = if direction == LayoutDirection::BottomToTop {
                    layer_count.saturating_sub(1) - li
                } else {
                    li
                };
                let y = CANVAS_PADDING + (visual_layer as f32) * (NODE_HEIGHT + LAYER_GAP);
                let layer_span = (layer.len() as f32) * NODE_WIDTH
                    + ((layer.len().saturating_sub(1)) as f32) * NODE_GAP;
                let x_offset = (total_cross_span - layer_span) * 0.5;
                for (ni, id) in layer.iter().enumerate() {
                    let x = CANVAS_PADDING
                        + x_offset
                        + (ni as f32) * (NODE_WIDTH + NODE_GAP);
                    pos_by_id.insert(id.clone(), (x, y));
                    max_x = max_x.max(x + NODE_WIDTH);
                    max_y = max_y.max(y + NODE_HEIGHT);
                }
            }
        }
    }

    let mut nodes = Vec::with_capacity(visible_ids.len());
    for layer in &layers {
        for id in layer {
            if let (Some(node), Some(&(x, y))) = (dag.nodes.get(id), pos_by_id.get(id)) {
                nodes.push(PositionedNode {
                    id: node.id.clone(),
                    title: node.title.clone(),
                    status: node.status,
                    is_red_link: node.is_red_link,
                    is_cyclic: node.in_cycle,
                    depth: node.depth,
                    in_degree: node.dependencies.len(),
                    out_degree: node.dependents.len(),
                    citation_count: node.citation_count,
                    x,
                    y,
                    width: NODE_WIDTH,
                    height: NODE_HEIGHT,
                    is_focused: focus_id.is_some_and(|fid| fid == node.id),
                });
            }
        }
    }

    let mut edges = Vec::new();
    for edge in &dag.edges {
        // In worldtree-core, `edge.source` depends on `edge.target`.
        // Visually we draw foundation (`edge.target`) -> derived concept (`edge.source`).
        if let (Some(&(fx, fy)), Some(&(tx, ty))) =
            (pos_by_id.get(&edge.target), pos_by_id.get(&edge.source))
        {
            let (from_x, from_y, to_x, to_y, ctrl_a_x, ctrl_a_y, ctrl_b_x, ctrl_b_y) =
                compute_edge_geometry(fx, fy, tx, ty, direction);
            edges.push(PositionedEdge {
                id: edge.id.clone(),
                from_id: edge.target.clone(),
                to_id: edge.source.clone(),
                target_term: edge.target_term.clone(),
                is_red_link: edge.is_red_link,
                is_cyclic: edge.in_cycle,
                from_x,
                from_y,
                to_x,
                to_y,
                ctrl_a_x,
                ctrl_a_y,
                ctrl_b_x,
                ctrl_b_y,
            });
        }
    }

    GraphLayout {
        nodes,
        edges,
        bounds_width: (max_x + CANVAS_PADDING).max(320.0),
        bounds_height: (max_y + CANVAS_PADDING).max(240.0),
        layer_count,
    }
}

pub fn verify_no_node_overlap(layout: &GraphLayout) -> bool {
    for i in 0..layout.nodes.len() {
        let a = &layout.nodes[i];
        for b in &layout.nodes[i + 1..] {
            let x_overlap = a.x < b.x + b.width && a.x + a.width > b.x;
            let y_overlap = a.y < b.y + b.height && a.y + a.height > b.y;
            if x_overlap && y_overlap {
                return false;
            }
        }
    }
    true
}

fn node_sort_rank(node: &DagNode) -> u8 {
    match node.status {
        DagNodeStatus::Anchor => 0,
        DagNodeStatus::Active => 1,
        DagNodeStatus::Redlink => 2,
    }
}

fn reorder_layer_by_barycenter(
    layer: &mut [String],
    neighbor_pos: &HashMap<String, usize>,
    dag: &DagReport,
    use_dependencies: bool,
) {
    let original_pos: HashMap<String, usize> = layer
        .iter()
        .enumerate()
        .map(|(i, id)| (id.clone(), i))
        .collect();

    layer.sort_by(|a, b| {
        let ba = barycenter_score(a, neighbor_pos, dag, use_dependencies)
            .unwrap_or_else(|| original_pos[a] as f32);
        let bb = barycenter_score(b, neighbor_pos, dag, use_dependencies)
            .unwrap_or_else(|| original_pos[b] as f32);
        ba.total_cmp(&bb).then_with(|| a.cmp(b))
    });
}

fn barycenter_score(
    id: &str,
    neighbor_pos: &HashMap<String, usize>,
    dag: &DagReport,
    use_dependencies: bool,
) -> Option<f32> {
    let node = dag.nodes.get(id)?;
    let neighbors = if use_dependencies {
        &node.dependencies
    } else {
        &node.dependents
    };
    let mut sum = 0usize;
    let mut count = 0usize;
    for nid in neighbors {
        if let Some(&pos) = neighbor_pos.get(nid) {
            sum += pos;
            count += 1;
        }
    }
    if count == 0 {
        None
    } else {
        Some(sum as f32 / count as f32)
    }
}

fn pick_default_focus_id(dag: &DagReport) -> Option<String> {
    dag.nodes
        .values()
        .filter(|n| !n.is_red_link)
        .max_by(|a, b| {
            a.depth
                .cmp(&b.depth)
                .then_with(|| a.dependencies.len().cmp(&b.dependencies.len()))
                .then_with(|| b.id.cmp(&a.id))
        })
        .or_else(|| dag.nodes.values().next())
        .map(|n| n.id.clone())
}

fn compute_edge_geometry(
    fx: f32,
    fy: f32,
    tx: f32,
    ty: f32,
    direction: LayoutDirection,
) -> (f32, f32, f32, f32, f32, f32, f32, f32) {
    match direction {
        LayoutDirection::LeftToRight => {
            if tx >= fx {
                let from_x = fx + NODE_WIDTH;
                let from_y = fy + NODE_HEIGHT * 0.5;
                let to_x = tx;
                let to_y = ty + NODE_HEIGHT * 0.5;
                let dx = ((to_x - from_x).abs() * 0.5).max(36.0);
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x + dx,
                    from_y,
                    to_x - dx,
                    to_y,
                )
            } else {
                // Back-edge (e.g., cycle or same-layer edge): arch gently above cards
                let from_x = fx + NODE_WIDTH * 0.5;
                let from_y = fy;
                let to_x = tx + NODE_WIDTH * 0.5;
                let to_y = ty;
                let arch = 44.0_f32;
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x,
                    from_y - arch,
                    to_x,
                    to_y - arch,
                )
            }
        }
        LayoutDirection::TopToBottom => {
            if ty >= fy {
                let from_x = fx + NODE_WIDTH * 0.5;
                let from_y = fy + NODE_HEIGHT;
                let to_x = tx + NODE_WIDTH * 0.5;
                let to_y = ty;
                let dy = ((to_y - from_y).abs() * 0.5).max(36.0);
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x,
                    from_y + dy,
                    to_x,
                    to_y - dy,
                )
            } else {
                let from_x = fx + NODE_WIDTH;
                let from_y = fy + NODE_HEIGHT * 0.5;
                let to_x = tx + NODE_WIDTH;
                let to_y = ty + NODE_HEIGHT * 0.5;
                let arch = 44.0_f32;
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x + arch,
                    from_y,
                    to_x + arch,
                    to_y,
                )
            }
        }
        LayoutDirection::BottomToTop => {
            if fy >= ty {
                let from_x = fx + NODE_WIDTH * 0.5;
                let from_y = fy;
                let to_x = tx + NODE_WIDTH * 0.5;
                let to_y = ty + NODE_HEIGHT;
                let dy = ((from_y - to_y).abs() * 0.5).max(36.0);
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x,
                    from_y - dy,
                    to_x,
                    to_y + dy,
                )
            } else {
                let from_x = fx + NODE_WIDTH;
                let from_y = fy + NODE_HEIGHT * 0.5;
                let to_x = tx + NODE_WIDTH;
                let to_y = ty + NODE_HEIGHT * 0.5;
                let arch = 44.0_f32;
                (
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                    from_x + arch,
                    from_y,
                    to_x + arch,
                    to_y,
                )
            }
        }
    }
}
