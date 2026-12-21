import ELK from 'elkjs/lib/elk.bundled.js';
import type { Edge } from '@xyflow/react';
import type { ConceptFlowNode } from './ConceptNode';

const elk = new ELK();

const NODE_WIDTH = 196;
const NODE_HEIGHT = 88;

export async function layoutDagWithElk(
  nodes: ConceptFlowNode[],
  edges: Edge[],
  direction: 'BT' | 'TB'
): Promise<{ nodes: ConceptFlowNode[]; edges: Edge[] }> {
  if (nodes.length === 0) return { nodes, edges };

  const elkDirection = direction === 'BT' ? 'DOWN' : 'UP';

  try {
    const graph = {
      id: 'concept-dag-root',
      layoutOptions: {
        'elk.algorithm': 'layered',
        'elk.direction': elkDirection,
        'elk.spacing.nodeNode': '48',
        'elk.layered.spacing.nodeNodeBetweenLayers': '78',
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
            x: idx * (NODE_WIDTH + 48),
            y: rowIndex * (NODE_HEIGHT + 78),
          },
        });
      });
    }
    return { nodes: fallbackNodes, edges };
  }
}
