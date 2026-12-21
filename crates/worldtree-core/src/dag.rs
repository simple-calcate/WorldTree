use crate::models::{
    ConceptCard, ConceptStatus, CycleInfo, DagEdge, DagNode, DagNodeStatus, DagReport, LogicCard,
    RedLinkConceptRef, RedLinkEntry, RedLinkLogicRef,
};
use crate::parser::extract_bracket_links;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

pub fn make_redlink_node_id(term: &str) -> String {
    format!("redlink:{}", term.trim())
}

pub fn is_redlink_node_id(node_id: &str) -> bool {
    node_id.starts_with("redlink:")
}

pub fn get_redlink_term(node_id: &str) -> &str {
    node_id.strip_prefix("redlink:").unwrap_or(node_id)
}

struct RedLinkAccumulator {
    term: String,
    node_id: String,
    citation_count: usize,
    cited_by_concepts: BTreeMap<String, RedLinkConceptRef>,
    cited_by_logic: BTreeMap<String, RedLinkLogicRef>,
}

enum RedLinkSource<'a> {
    Concept {
        id: &'a str,
        title: &'a str,
        in_definition: bool,
    },
    Logic {
        id: &'a str,
        title: &'a str,
    },
}

pub fn build_dag_report(concepts: &[ConceptCard], logic_cards: &[LogicCard]) -> DagReport {
    let mut term_to_node_id: BTreeMap<String, String> = BTreeMap::new();

    for card in concepts {
        term_to_node_id.insert(card.id.clone(), card.id.clone());
        term_to_node_id.insert(card.title.trim().to_string(), card.id.clone());
        for alias in &card.aliases {
            let cleaned = alias.trim();
            if !cleaned.is_empty() && !term_to_node_id.contains_key(cleaned) {
                term_to_node_id.insert(cleaned.to_string(), card.id.clone());
            }
        }
    }

    let mut nodes: BTreeMap<String, DagNode> = BTreeMap::new();
    let mut edges: Vec<DagEdge> = Vec::new();
    let mut seen_edges: HashSet<String> = HashSet::new();

    for card in concepts {
        nodes.insert(
            card.id.clone(),
            DagNode {
                id: card.id.clone(),
                title: card.title.clone(),
                is_red_link: false,
                status: match card.status {
                    ConceptStatus::Active => DagNodeStatus::Active,
                    ConceptStatus::Anchor => DagNodeStatus::Anchor,
                },
                depth: 0,
                dependencies: Vec::new(),
                dependents: Vec::new(),
                in_cycle: false,
                citation_count: 0,
            },
        );
    }

    let mut red_link_map: BTreeMap<String, RedLinkAccumulator> = BTreeMap::new();

    let register_red_link = |term: &str,
                             source: RedLinkSource<'_>,
                             nodes: &mut BTreeMap<String, DagNode>,
                             red_link_map: &mut BTreeMap<String, RedLinkAccumulator>|
     -> String {
        let clean_term = term.trim();
        let node_id = make_redlink_node_id(clean_term);
        nodes.entry(node_id.clone()).or_insert_with(|| DagNode {
            id: node_id.clone(),
            title: clean_term.to_string(),
            is_red_link: true,
            status: DagNodeStatus::Redlink,
            depth: 0,
            dependencies: Vec::new(),
            dependents: Vec::new(),
            in_cycle: false,
            citation_count: 0,
        });

        let entry = red_link_map
            .entry(clean_term.to_string())
            .or_insert_with(|| RedLinkAccumulator {
                term: clean_term.to_string(),
                node_id: node_id.clone(),
                citation_count: 0,
                cited_by_concepts: BTreeMap::new(),
                cited_by_logic: BTreeMap::new(),
            });

        match source {
            RedLinkSource::Concept {
                id,
                title,
                in_definition,
            } => {
                if let Some(existing) = entry.cited_by_concepts.get_mut(id) {
                    if in_definition {
                        existing.in_definition = true;
                    }
                } else {
                    entry.cited_by_concepts.insert(
                        id.to_string(),
                        RedLinkConceptRef {
                            id: id.to_string(),
                            title: title.to_string(),
                            in_definition,
                        },
                    );
                    entry.citation_count += 1;
                    if let Some(n) = nodes.get_mut(&node_id) {
                        n.citation_count += 1;
                    }
                }
            }
            RedLinkSource::Logic { id, title } => {
                if !entry.cited_by_logic.contains_key(id) {
                    entry.cited_by_logic.insert(
                        id.to_string(),
                        RedLinkLogicRef {
                            id: id.to_string(),
                            title: title.to_string(),
                        },
                    );
                    entry.citation_count += 1;
                    if let Some(n) = nodes.get_mut(&node_id) {
                        n.citation_count += 1;
                    }
                }
            }
        }

        node_id
    };

    for card in concepts {
        let def_terms = extract_bracket_links(&card.definition);
        let mut dep_vec: Vec<String> = Vec::new();
        let mut dep_seen: HashSet<String> = HashSet::new();

        for term in def_terms {
            let resolved = term_to_node_id.get(&term).cloned();
            let (target_id, is_red_link) = match resolved {
                Some(rid) if nodes.contains_key(&rid) => (rid, false),
                _ => (
                    register_red_link(
                        &term,
                        RedLinkSource::Concept {
                            id: &card.id,
                            title: &card.title,
                            in_definition: true,
                        },
                        &mut nodes,
                        &mut red_link_map,
                    ),
                    true,
                ),
            };

            if dep_seen.insert(target_id.clone()) {
                dep_vec.push(target_id.clone());
            }

            let edge_id = format!("{}->{target_id}", card.id);
            if seen_edges.insert(edge_id.clone()) {
                edges.push(DagEdge {
                    id: edge_id,
                    source: card.id.clone(),
                    target: target_id,
                    target_term: term,
                    is_red_link,
                    in_cycle: false,
                });
            }
        }

        if let Some(node) = nodes.get_mut(&card.id) {
            node.dependencies = dep_vec.clone();
        }
        for dep_id in &dep_vec {
            if let Some(dep_node) = nodes.get_mut(dep_id) {
                dep_node.dependents.push(card.id.clone());
                if !dep_node.is_red_link {
                    dep_node.citation_count += 1;
                }
            }
        }

        // Secondary sections (anchorCriterion, examples, dialogues) -> redlink discovery only
        let mut secondary_terms_seen: HashSet<String> = HashSet::new();
        let mut secondary_terms: Vec<String> = Vec::new();
        let mut collect_secondary = |text: &str| {
            for t in extract_bracket_links(text) {
                if secondary_terms_seen.insert(t.clone()) {
                    secondary_terms.push(t);
                }
            }
        };

        collect_secondary(&card.anchor_criterion);
        for ex in &card.examples {
            collect_secondary(&ex.content);
            collect_secondary(&ex.reason);
        }
        for br in &card.dialogues {
            for turn in &br.turns {
                collect_secondary(&turn.content);
            }
        }

        for term in secondary_terms {
            if !term_to_node_id.contains_key(&term) {
                register_red_link(
                    &term,
                    RedLinkSource::Concept {
                        id: &card.id,
                        title: &card.title,
                        in_definition: false,
                    },
                    &mut nodes,
                    &mut red_link_map,
                );
            }
        }
    }

    for l_card in logic_cards {
        let mut chunks = Vec::with_capacity(2 + l_card.steps.len());
        chunks.push(l_card.premise.as_str());
        for s in &l_card.steps {
            chunks.push(s.as_str());
        }
        chunks.push(l_card.conclusion.as_str());
        let logic_text = chunks.join("\n");
        for term in extract_bracket_links(&logic_text) {
            if let Some(resolved_id) = term_to_node_id.get(&term) {
                if let Some(n) = nodes.get_mut(resolved_id) {
                    n.citation_count += 1;
                }
            } else {
                register_red_link(
                    &term,
                    RedLinkSource::Logic {
                        id: &l_card.id,
                        title: &l_card.title,
                    },
                    &mut nodes,
                    &mut red_link_map,
                );
            }
        }
    }

    // Tarjan's SCC + Johnson's simple cycle enumeration
    const MAX_CYCLES: usize = 256;

    let all_node_ids: Vec<String> = nodes.keys().cloned().collect();
    let n_nodes = all_node_ids.len();
    let id_to_idx: HashMap<&str, usize> = all_node_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
    let mut has_self_loop: Vec<bool> = vec![false; n_nodes];
    for (u_idx, uid) in all_node_ids.iter().enumerate() {
        if let Some(node) = nodes.get(uid) {
            for dep in &node.dependencies {
                if let Some(&v_idx) = id_to_idx.get(dep.as_str()) {
                    if u_idx == v_idx {
                        has_self_loop[u_idx] = true;
                    } else {
                        adj[u_idx].push(v_idx);
                    }
                }
            }
        }
    }

    fn compute_sccs(subset: &[usize], adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
        if subset.is_empty() {
            return Vec::new();
        }
        let max_idx = subset.iter().copied().max().unwrap_or(0);
        let mut local_map = vec![usize::MAX; max_idx + 1];
        for (local_i, &global_i) in subset.iter().enumerate() {
            local_map[global_i] = local_i;
        }
        let k = subset.len();
        let mut indices = vec![usize::MAX; k];
        let mut lowlink = vec![0usize; k];
        let mut on_stack = vec![false; k];
        let mut tarjan_stack: Vec<usize> = Vec::new();
        let mut next_index = 0usize;
        let mut sccs: Vec<Vec<usize>> = Vec::new();

        #[allow(clippy::too_many_arguments)]
        fn strongconnect(
            v: usize,
            subset: &[usize],
            adj: &[Vec<usize>],
            local_map: &[usize],
            indices: &mut [usize],
            lowlink: &mut [usize],
            on_stack: &mut [bool],
            tarjan_stack: &mut Vec<usize>,
            next_index: &mut usize,
            sccs: &mut Vec<Vec<usize>>,
        ) {
            indices[v] = *next_index;
            lowlink[v] = *next_index;
            *next_index += 1;
            tarjan_stack.push(v);
            on_stack[v] = true;

            let global_v = subset[v];
            for &global_w in &adj[global_v] {
                if global_w >= local_map.len() {
                    continue;
                }
                let w = local_map[global_w];
                if w == usize::MAX {
                    continue;
                }
                if indices[w] == usize::MAX {
                    strongconnect(
                        w,
                        subset,
                        adj,
                        local_map,
                        indices,
                        lowlink,
                        on_stack,
                        tarjan_stack,
                        next_index,
                        sccs,
                    );
                    if lowlink[w] < lowlink[v] {
                        lowlink[v] = lowlink[w];
                    }
                } else if on_stack[w] && indices[w] < lowlink[v] {
                    lowlink[v] = indices[w];
                }
            }

            if lowlink[v] == indices[v] {
                let mut component = Vec::new();
                while let Some(w) = tarjan_stack.pop() {
                    on_stack[w] = false;
                    component.push(subset[w]);
                    if w == v {
                        break;
                    }
                }
                component.sort_unstable();
                sccs.push(component);
            }
        }

        for v in 0..k {
            if indices[v] == usize::MAX {
                strongconnect(
                    v,
                    subset,
                    adj,
                    &local_map,
                    &mut indices,
                    &mut lowlink,
                    &mut on_stack,
                    &mut tarjan_stack,
                    &mut next_index,
                    &mut sccs,
                );
            }
        }

        sccs
    }

    let full_subset: Vec<usize> = (0..n_nodes).collect();
    let mut sccs = compute_sccs(&full_subset, &adj);
    sccs.sort_by(|a, b| a.first().cmp(&b.first()));

    let mut scc_of = vec![0usize; n_nodes];
    let mut is_cyclic_scc = vec![false; sccs.len()];
    let mut cyclic_node_ids: BTreeSet<String> = BTreeSet::new();
    let mut cyclic_edge_ids: BTreeSet<String> = BTreeSet::new();

    for (scc_idx, comp) in sccs.iter().enumerate() {
        let cyclic = comp.len() >= 2 || (comp.len() == 1 && has_self_loop[comp[0]]);
        is_cyclic_scc[scc_idx] = cyclic;
        for &u in comp {
            scc_of[u] = scc_idx;
            if cyclic {
                cyclic_node_ids.insert(all_node_ids[u].clone());
            }
        }
    }

    for edge in &edges {
        if let (Some(&u), Some(&v)) = (
            id_to_idx.get(edge.source.as_str()),
            id_to_idx.get(edge.target.as_str()),
        ) && scc_of[u] == scc_of[v]
            && is_cyclic_scc[scc_of[u]]
        {
            cyclic_edge_ids.insert(edge.id.clone());
        }
    }

    let mut cycles: Vec<CycleInfo> = Vec::new();
    let mut seen_cycle_sigs: HashSet<String> = HashSet::new();

    fn push_cycle(
        closed_node_ids: Vec<String>,
        nodes: &BTreeMap<String, DagNode>,
        cycles: &mut Vec<CycleInfo>,
        seen_cycle_sigs: &mut HashSet<String>,
        max_cycles: usize,
    ) {
        if closed_node_ids.len() < 2 || cycles.len() >= max_cycles {
            return;
        }
        let cycle_segment = &closed_node_ids[..closed_node_ids.len() - 1];
        if let Some((min_pos, _)) = cycle_segment.iter().enumerate().min_by(|a, b| a.1.cmp(b.1)) {
            let mut canonical_parts = Vec::with_capacity(cycle_segment.len());
            canonical_parts.extend_from_slice(&cycle_segment[min_pos..]);
            canonical_parts.extend_from_slice(&cycle_segment[..min_pos]);
            let canonical = canonical_parts.join("->");
            if seen_cycle_sigs.insert(canonical) {
                let titles: Vec<String> = closed_node_ids
                    .iter()
                    .map(|nid| {
                        nodes
                            .get(nid)
                            .map(|n| n.title.clone())
                            .unwrap_or_else(|| nid.clone())
                    })
                    .collect();
                let path_display = titles.join(" → ");
                cycles.push(CycleInfo {
                    node_ids: closed_node_ids,
                    titles,
                    path_display,
                });
            }
        }
    }

    fn johnson_unblock(u: usize, blocked: &mut [bool], b_map: &mut [Vec<usize>]) {
        blocked[u] = false;
        let deps = std::mem::take(&mut b_map[u]);
        for w in deps {
            if blocked[w] {
                johnson_unblock(w, blocked, b_map);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn johnson_circuit(
        v: usize,
        s: usize,
        sub_adj: &[Vec<usize>],
        local_to_global: &[usize],
        blocked: &mut [bool],
        b_map: &mut [Vec<usize>],
        path: &mut Vec<usize>,
        all_node_ids: &[String],
        nodes: &BTreeMap<String, DagNode>,
        cycles: &mut Vec<CycleInfo>,
        seen_cycle_sigs: &mut HashSet<String>,
        max_cycles: usize,
    ) -> bool {
        if cycles.len() >= max_cycles {
            return true;
        }
        let mut found = false;
        path.push(v);
        blocked[v] = true;

        for &w in &sub_adj[v] {
            if cycles.len() >= max_cycles {
                found = true;
                break;
            }
            if w == s {
                let mut closed_node_ids: Vec<String> = path
                    .iter()
                    .map(|&li| all_node_ids[local_to_global[li]].clone())
                    .collect();
                closed_node_ids.push(all_node_ids[local_to_global[s]].clone());
                push_cycle(
                    closed_node_ids,
                    nodes,
                    cycles,
                    seen_cycle_sigs,
                    max_cycles,
                );
                found = true;
            } else if !blocked[w]
                && johnson_circuit(
                    w,
                    s,
                    sub_adj,
                    local_to_global,
                    blocked,
                    b_map,
                    path,
                    all_node_ids,
                    nodes,
                    cycles,
                    seen_cycle_sigs,
                    max_cycles,
                )
            {
                found = true;
            }
        }

        if found {
            johnson_unblock(v, blocked, b_map);
        } else {
            for &w in &sub_adj[v] {
                if !b_map[w].contains(&v) {
                    b_map[w].push(v);
                }
            }
        }

        path.pop();
        found
    }

    // 1. Self-loops
    for (u_idx, &self_loop) in has_self_loop.iter().enumerate() {
        if self_loop {
            if cycles.len() >= MAX_CYCLES {
                break;
            }
            let nid = &all_node_ids[u_idx];
            push_cycle(
                vec![nid.clone(), nid.clone()],
                &nodes,
                &mut cycles,
                &mut seen_cycle_sigs,
                MAX_CYCLES,
            );
        }
    }

    // 2. Elementary cycles in each SCC of size >= 2 via Johnson's algorithm
    for comp in &sccs {
        if comp.len() < 2 || cycles.len() >= MAX_CYCLES {
            continue;
        }
        for start_pos in 0..comp.len() {
            if cycles.len() >= MAX_CYCLES {
                break;
            }
            let s_global = comp[start_pos];
            let sub_sccs = compute_sccs(&comp[start_pos..], &adj);
            let Some(target_scc) = sub_sccs.into_iter().find(|c| c.contains(&s_global)) else {
                continue;
            };
            if target_scc.len() < 2 {
                continue;
            }

            let k = target_scc.len();
            let mut global_to_local: HashMap<usize, usize> = HashMap::with_capacity(k);
            for (li, &gi) in target_scc.iter().enumerate() {
                global_to_local.insert(gi, li);
            }
            let mut sub_adj: Vec<Vec<usize>> = vec![Vec::new(); k];
            for (li, &gi) in target_scc.iter().enumerate() {
                for &gw in &adj[gi] {
                    if let Some(&lw) = global_to_local.get(&gw) {
                        sub_adj[li].push(lw);
                    }
                }
            }

            let s_local = global_to_local[&s_global];
            let mut blocked = vec![false; k];
            let mut b_map = vec![Vec::new(); k];
            let mut path = Vec::new();
            johnson_circuit(
                s_local,
                s_local,
                &sub_adj,
                &target_scc,
                &mut blocked,
                &mut b_map,
                &mut path,
                &all_node_ids,
                &nodes,
                &mut cycles,
                &mut seen_cycle_sigs,
                MAX_CYCLES,
            );
        }
    }

    for nid in &cyclic_node_ids {
        if let Some(node) = nodes.get_mut(nid) {
            node.in_cycle = true;
        }
    }
    for edge in &mut edges {
        if cyclic_edge_ids.contains(&edge.id) {
            edge.in_cycle = true;
        }
    }

    // Dynamic bottom-up depth
    let mut memo_depth: HashMap<String, usize> = HashMap::new();
    let mut visiting: HashSet<String> = HashSet::new();

    fn compute_depth(
        node_id: &str,
        nodes: &BTreeMap<String, DagNode>,
        memo: &mut HashMap<String, usize>,
        visiting: &mut HashSet<String>,
    ) -> usize {
        if let Some(&d) = memo.get(node_id) {
            return d;
        }
        let Some(node) = nodes.get(node_id) else {
            return 0;
        };
        if node.is_red_link || node.status == DagNodeStatus::Anchor || node.dependencies.is_empty()
        {
            memo.insert(node_id.to_string(), 0);
            return 0;
        }
        if visiting.contains(node_id) {
            return 0;
        }

        visiting.insert(node_id.to_string());
        let mut max_child = 0usize;
        let mut has_non_self_dep = false;
        for dep_id in &node.dependencies {
            if dep_id == node_id {
                continue;
            }
            has_non_self_dep = true;
            let d = compute_depth(dep_id, nodes, memo, visiting);
            if d > max_child {
                max_child = d;
            }
        }
        visiting.remove(node_id);

        let depth = if has_non_self_dep { max_child + 1 } else { 0 };
        memo.insert(node_id.to_string(), depth);
        depth
    }

    let mut max_depth = 0usize;
    let mut depth_distribution: BTreeMap<usize, usize> = BTreeMap::new();
    let all_ids: Vec<String> = nodes.keys().cloned().collect();
    for id in all_ids {
        let d = compute_depth(&id, &nodes, &mut memo_depth, &mut visiting);
        if let Some(n) = nodes.get_mut(&id) {
            n.depth = d;
        }
        if d > max_depth {
            max_depth = d;
        }
        *depth_distribution.entry(d).or_insert(0) += 1;
    }

    let mut red_links: Vec<RedLinkEntry> = red_link_map
        .into_values()
        .map(|entry| RedLinkEntry {
            term: entry.term,
            node_id: entry.node_id,
            citation_count: entry.citation_count,
            cited_by_concepts: entry.cited_by_concepts.into_values().collect(),
            cited_by_logic: entry.cited_by_logic.into_values().collect(),
        })
        .collect();
    red_links.sort_by(|a, b| {
        b.citation_count
            .cmp(&a.citation_count)
            .then_with(|| a.term.cmp(&b.term))
    });

    DagReport {
        nodes,
        edges,
        cycles,
        cyclic_node_ids,
        cyclic_edge_ids,
        red_links,
        max_depth,
        depth_distribution,
        term_to_node_id,
    }
}

pub fn get_subtree_node_ids(
    report: &DagReport,
    focus_id: &str,
    max_hops: usize,
) -> HashSet<String> {
    let mut result = HashSet::new();
    if !report.nodes.contains_key(focus_id) {
        return result;
    }
    result.insert(focus_id.to_string());

    // Downstream BFS (dependencies)
    let mut down_queue = VecDeque::new();
    let mut down_visited = HashSet::new();
    down_queue.push_back((focus_id.to_string(), 0usize));
    down_visited.insert(focus_id.to_string());
    while let Some((id, dist)) = down_queue.pop_front() {
        if dist >= max_hops {
            continue;
        }
        if let Some(node) = report.nodes.get(&id) {
            for dep_id in &node.dependencies {
                result.insert(dep_id.clone());
                if down_visited.insert(dep_id.clone()) {
                    down_queue.push_back((dep_id.clone(), dist + 1));
                }
            }
        }
    }

    // Upstream BFS (dependents)
    let mut up_queue = VecDeque::new();
    let mut up_visited = HashSet::new();
    up_queue.push_back((focus_id.to_string(), 0usize));
    up_visited.insert(focus_id.to_string());
    while let Some((id, dist)) = up_queue.pop_front() {
        if dist >= max_hops {
            continue;
        }
        if let Some(node) = report.nodes.get(&id) {
            for parent_id in &node.dependents {
                result.insert(parent_id.clone());
                if up_visited.insert(parent_id.clone()) {
                    up_queue.push_back((parent_id.clone(), dist + 1));
                }
            }
        }
    }

    result
}
