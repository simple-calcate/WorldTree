import { extractBracketLinks } from './parser';
import type {
  ConceptCard,
  CycleInfo,
  DagEdgeInfo,
  DagNodeInfo,
  DagReport,
  LogicCard,
  RedLinkEntry,
} from './types';

export function makeRedLinkNodeId(term: string): string {
  return `redlink:${term.trim()}`;
}

export function isRedLinkNodeId(nodeId: string): boolean {
  return nodeId.startsWith('redlink:');
}

export function getRedLinkTerm(nodeId: string): string {
  return isRedLinkNodeId(nodeId) ? nodeId.slice('redlink:'.length) : nodeId;
}

/**
 * Computes the complete dynamic DAG report:
 * - Resolves [[term]] links to concept IDs (by title, alias, or id) or redlink nodes
 * - Detects ALL dependency cycles via DFS 3-color traversal and records exact cycle paths
 * - Computes dynamic bottom-up topological depth (leaves/anchors/redlinks = 0, others = max(deps) + 1)
 * - Aggregates Red Link task pool sorted by citation count descending
 */
export function buildDagReport(concepts: ConceptCard[], logicCards: LogicCard[] = []): DagReport {
  const termToNodeId: Record<string, string> = {};
  const conceptById: Record<string, ConceptCard> = {};

  for (const card of concepts) {
    conceptById[card.id] = card;
    termToNodeId[card.id] = card.id;
    termToNodeId[card.title.trim()] = card.id;
    for (const alias of card.aliases) {
      const cleaned = alias.trim();
      if (cleaned && !termToNodeId[cleaned]) {
        termToNodeId[cleaned] = card.id;
      }
    }
  }

  const nodes: Record<string, DagNodeInfo> = {};
  const edges: DagEdgeInfo[] = [];
  const edgeMap = new Map<string, DagEdgeInfo>();

  // Initialize defined concept nodes
  for (const card of concepts) {
    nodes[card.id] = {
      id: card.id,
      title: card.title,
      isRedLink: false,
      status: card.status,
      depth: 0,
      dependencies: [],
      dependents: [],
      inCycle: false,
      citationCount: 0,
    };
  }

  // Track red links across definitions, examples, dialogues, and logic cards
  const redLinkMap = new Map<
    string,
    {
      term: string;
      nodeId: string;
      citationCount: number;
      citedByConcepts: Map<string, { id: string; title: string; inDefinition: boolean }>;
      citedByLogic: Map<string, { id: string; title: string }>;
    }
  >();

  const registerRedLink = (
    term: string,
    source: { kind: 'concept'; id: string; title: string; inDefinition: boolean } | { kind: 'logic'; id: string; title: string }
  ): string => {
    const cleanTerm = term.trim();
    const nodeId = makeRedLinkNodeId(cleanTerm);
    if (!nodes[nodeId]) {
      nodes[nodeId] = {
        id: nodeId,
        title: cleanTerm,
        isRedLink: true,
        status: 'redlink',
        depth: 0,
        dependencies: [],
        dependents: [],
        inCycle: false,
        citationCount: 0,
      };
    }

    let entry = redLinkMap.get(cleanTerm);
    if (!entry) {
      entry = {
        term: cleanTerm,
        nodeId,
        citationCount: 0,
        citedByConcepts: new Map(),
        citedByLogic: new Map(),
      };
      redLinkMap.set(cleanTerm, entry);
    }

    if (source.kind === 'concept') {
      const existing = entry.citedByConcepts.get(source.id);
      if (!existing) {
        entry.citedByConcepts.set(source.id, {
          id: source.id,
          title: source.title,
          inDefinition: source.inDefinition,
        });
        entry.citationCount += 1;
        nodes[nodeId].citationCount += 1;
      } else if (source.inDefinition) {
        existing.inDefinition = true;
      }
    } else {
      if (!entry.citedByLogic.has(source.id)) {
        entry.citedByLogic.set(source.id, { id: source.id, title: source.title });
        entry.citationCount += 1;
        nodes[nodeId].citationCount += 1;
      }
    }

    return nodeId;
  };

  // Build structural DAG edges from `直白定义` (definition)
  for (const card of concepts) {
    const defTerms = extractBracketLinks(card.definition);
    const depSet = new Set<string>();

    for (const term of defTerms) {
      const resolvedId = termToNodeId[term];
      let targetId: string;
      let isRedLink = false;

      if (resolvedId && nodes[resolvedId]) {
        targetId = resolvedId;
      } else {
        targetId = registerRedLink(term, {
          kind: 'concept',
          id: card.id,
          title: card.title,
          inDefinition: true,
        });
        isRedLink = true;
      }

      depSet.add(targetId);
      const edgeId = `${card.id}->${targetId}`;
      if (!edgeMap.has(edgeId)) {
        const edge: DagEdgeInfo = {
          id: edgeId,
          source: card.id,
          target: targetId,
          targetTerm: term,
          isRedLink,
          inCycle: false,
        };
        edgeMap.set(edgeId, edge);
        edges.push(edge);
      }
    }

    nodes[card.id].dependencies = Array.from(depSet);
    for (const depId of depSet) {
      if (nodes[depId]) {
        nodes[depId].dependents.push(card.id);
        if (!nodes[depId].isRedLink) {
          nodes[depId].citationCount += 1;
        }
      }
    }

    // Also scan secondary sections (examples & dialogues) for Red Link discovery
    const secondaryChunks = [
      card.anchorCriterion,
      ...card.examples.flatMap((ex) => [ex.content, ex.reason]),
      ...card.dialogues.flatMap((br) => br.turns.map((t) => t.content)),
    ];
    const secondaryTerms = new Set(secondaryChunks.flatMap((chunk) => extractBracketLinks(chunk)));
    for (const term of secondaryTerms) {
      const resolvedId = termToNodeId[term];
      if (!resolvedId) {
        registerRedLink(term, {
          kind: 'concept',
          id: card.id,
          title: card.title,
          inDefinition: false,
        });
      }
    }
  }

  // Scan logic cards for Red Links & citation counts
  for (const lCard of logicCards) {
    const logicText = [lCard.premise, ...lCard.steps, lCard.conclusion].join('\n');
    const terms = extractBracketLinks(logicText);
    for (const term of terms) {
      const resolvedId = termToNodeId[term];
      if (!resolvedId) {
        registerRedLink(term, { kind: 'logic', id: lCard.id, title: lCard.title });
      } else if (nodes[resolvedId]) {
        nodes[resolvedId].citationCount += 1;
      }
    }
  }

  // DFS 3-color cycle detection + canonical cycle path extraction
  const color: Record<string, 0 | 1 | 2> = {}; // 0=white, 1=gray, 2=black
  const stack: string[] = [];
  const cycles: CycleInfo[] = [];
  const seenCycleSignatures = new Set<string>();
  const cyclicNodeIds = new Set<string>();
  const cyclicEdgeIds = new Set<string>();

  const dfs = (u: string) => {
    color[u] = 1;
    stack.push(u);

    const deps = nodes[u]?.dependencies || [];
    for (const v of deps) {
      if (color[v] === 1) {
        const idx = stack.indexOf(v);
        if (idx !== -1) {
          const cycleSegment = stack.slice(idx);
          const closedNodeIds = [...cycleSegment, v];
          // Canonicalize signature so A->B->A and B->A->B aren't duplicated
          const minNode = [...cycleSegment].sort()[0];
          const minPos = cycleSegment.indexOf(minNode);
          const canonical = [
            ...cycleSegment.slice(minPos),
            ...cycleSegment.slice(0, minPos),
          ].join('->');

          if (!seenCycleSignatures.has(canonical)) {
            seenCycleSignatures.add(canonical);
            const titles = closedNodeIds.map((nid) => nodes[nid]?.title || nid);
            cycles.push({
              nodeIds: closedNodeIds,
              titles,
              pathDisplay: titles.join(' → '),
            });
          }

          for (let i = 0; i < closedNodeIds.length - 1; i++) {
            const from = closedNodeIds[i];
            const to = closedNodeIds[i + 1];
            cyclicNodeIds.add(from);
            cyclicNodeIds.add(to);
            cyclicEdgeIds.add(`${from}->${to}`);
          }
        }
      } else if (!color[v]) {
        dfs(v);
      }
    }

    stack.pop();
    color[u] = 2;
  };

  for (const nodeId of Object.keys(nodes)) {
    if (!color[nodeId]) {
      dfs(nodeId);
    }
  }

  // Mark cyclic nodes & edges
  for (const nid of cyclicNodeIds) {
    if (nodes[nid]) nodes[nid].inCycle = true;
  }
  for (const edge of edges) {
    if (cyclicEdgeIds.has(edge.id)) {
      edge.inCycle = true;
    }
  }

  // Compute dynamic bottom-up depth:
  // Leaf nodes, anchor nodes, and Red Links have depth = 0
  // Active nodes with dependencies have depth = max(dep depths) + 1
  const memoDepth: Record<string, number> = {};
  const visiting = new Set<string>();

  const computeDepth = (nodeId: string): number => {
    if (memoDepth[nodeId] !== undefined) return memoDepth[nodeId];
    const node = nodes[nodeId];
    if (!node) return 0;
    if (node.isRedLink || node.status === 'anchor' || node.dependencies.length === 0) {
      memoDepth[nodeId] = 0;
      return 0;
    }

    if (visiting.has(nodeId)) {
      // Break cycle safely without crashing
      return 0;
    }

    visiting.add(nodeId);
    let maxChild = 0;
    let hasNonSelfDep = false;
    for (const depId of node.dependencies) {
      if (depId === nodeId) continue;
      hasNonSelfDep = true;
      const d = computeDepth(depId);
      if (d > maxChild) maxChild = d;
    }
    visiting.delete(nodeId);

    const depth = hasNonSelfDep ? maxChild + 1 : 0;
    memoDepth[nodeId] = depth;
    return depth;
  };

  let maxDepth = 0;
  const depthDistribution: Record<number, number> = {};

  for (const node of Object.values(nodes)) {
    node.depth = computeDepth(node.id);
    if (node.depth > maxDepth) maxDepth = node.depth;
    depthDistribution[node.depth] = (depthDistribution[node.depth] || 0) + 1;
  }

  // Sort Red Links descending by citation count, then alphabetically
  const redLinks: RedLinkEntry[] = Array.from(redLinkMap.values())
    .map((entry) => ({
      term: entry.term,
      nodeId: entry.nodeId,
      citationCount: entry.citationCount,
      citedByConcepts: Array.from(entry.citedByConcepts.values()),
      citedByLogic: Array.from(entry.citedByLogic.values()),
    }))
    .sort((a, b) => b.citationCount - a.citationCount || a.term.localeCompare(b.term, 'zh-CN'));

  return {
    nodes,
    edges,
    cycles,
    cyclicNodeIds,
    cyclicEdgeIds,
    redLinks,
    maxDepth,
    depthDistribution,
    termToNodeId,
  };
}

/**
 * Extracts a focused local subtree around a selected concept node:
 * - Upstream ("谁依赖它"): up to `hops` levels of dependents
 * - Downstream ("它依赖谁"): up to `hops` levels of dependencies
 */
export function getSubtreeNodeIds(
  report: DagReport,
  focusId: string,
  maxHops: number // Infinity for full connected ancestry + descendants
): Set<string> {
  const result = new Set<string>();
  if (!report.nodes[focusId]) return result;
  result.add(focusId);

  // Downstream BFS (dependencies)
  const downQueue: Array<{ id: string; dist: number }> = [{ id: focusId, dist: 0 }];
  const downVisited = new Set<string>([focusId]);
  while (downQueue.length > 0) {
    const { id, dist } = downQueue.shift()!;
    if (dist >= maxHops) continue;
    const node = report.nodes[id];
    if (!node) continue;
    for (const depId of node.dependencies) {
      result.add(depId);
      if (!downVisited.has(depId)) {
        downVisited.add(depId);
        downQueue.push({ id: depId, dist: dist + 1 });
      }
    }
  }

  // Upstream BFS (dependents)
  const upQueue: Array<{ id: string; dist: number }> = [{ id: focusId, dist: 0 }];
  const upVisited = new Set<string>([focusId]);
  while (upQueue.length > 0) {
    const { id, dist } = upQueue.shift()!;
    if (dist >= maxHops) continue;
    const node = report.nodes[id];
    if (!node) continue;
    for (const parentId of node.dependents) {
      result.add(parentId);
      if (!upVisited.has(parentId)) {
        upVisited.add(parentId);
        upQueue.push({ id: parentId, dist: dist + 1 });
      }
    }
  }

  return result;
}
