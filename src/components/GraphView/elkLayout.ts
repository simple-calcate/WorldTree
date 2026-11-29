import ELK from 'elkjs/lib/elk.bundled.js';
import type { Edge } from '@xyflow/react';
import type { ConceptFlowNode } from './ConceptNode';

const elk = new ELK();

const NODE_WIDTH = 196;
const NODE_HEIGHT = 86;

export async function layoutDagWithElk(
  nodes: ConceptFlowNode[],
  edges: Edge[],
  direction: 'BT' | 'TB'
): Promise<{ nodes: ConceptFlowNode[]; edges: Edge[] }> {
  if (nodes.length === 0) return { nodes, edges };

  // Notice: Edge direction is dependent (upper) -> dependency (lower).
  // In BT mode ("自底向上" — Anchors L0 at bottom, High-level concepts at top):
  // Source (higher L) goes DOWN to Target (lower L), so ELK direction = 'DOWN'.
  // In TB mode ("自顶向下" — Anchors L0 at top, High-level concepts below):
  // Source (higher L) sits BELOW Target (lower L), so ELK direction = 'UP'.
  const elkDirection = direction === 'BT' ? 'DOWN' : 'UP';

  try {
    const graph = {
      id: 'concept-dag-root',
      layoutOptions: {
        'elk.algorithm': 'layered',
        'elk.direction': elkDirection,
        'elk.spacing.nodeNode': '42',
        'elk.layered.spacing.nodeNodeBetweenLayers': '72',
        'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX',
        'elk.edgeRouting': 'SPLINES',
      },
      children: nodes.map((n) => ({
        id: n.id,
        width: NODE_WIDTH,
        height: NODE_HEIGHT,
      })),
      edges: edges.map((e) => ({
        id: e.id,
        sources: [e.source],
        targets: [e.target],
      })),
    };

    const laidOut = await elk.layout(graph);
    const posMap = new Map<string, { x: number; y: number }>();
    for (const child of laidOut.children || []) {
      posMap.set(child.id, { x: child.x ?? 0, y: child.y ?? 0 });
    }

    const positionedNodes: ConceptFlowNode[] = nodes.map((n) => ({
      ...n,
      position: posMap.get(n.id) || { x: 0, y: 0 },
    }));

    return { nodes: positionedNodes, edges };
  } catch {
    // Deterministic fallback grouped by computed topological depth
    const byDepth = new Map<number, ConceptFlowNode[]>();
    let maxDepth = 0;
    for (const n of nodes) {
      const d = n.data.depth;
      if (d > maxDepth) maxDepth = d;
      if (!byDepth.has(d)) byDepth.set(d, []);
      byDepth.get(d)!.push(n);
    }

    const fallbackNodes: ConceptFlowNode[] = [];
    for (const [depth, list] of byDepth.entries()) {
      const rowIndex = direction === 'BT' ? maxDepth - depth : depth;
      list.forEach((n, idx) => {
        fallbackNodes.push({
          ...n,
          position: {
            x: idx * (NODE_WIDTH + 40),
            y: rowIndex * (NODE_HEIGHT + 72),
          },
        });
      });
    }
    return { nodes: fallbackNodes, edges };
  }
}
