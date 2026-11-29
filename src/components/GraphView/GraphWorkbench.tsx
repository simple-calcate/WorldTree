import {
  Background,
  BackgroundVariant,
  Controls,
  MarkerType,
  MiniMap,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Edge,
  type NodeMouseHandler,
} from '@xyflow/react';
import {
  AlertTriangle,
  ArrowDownUp,
  ChevronUp,
  Plus,
  Search,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { getSubtreeNodeIds } from '../../engine/dagEngine';
import { useCorpusStore } from '../../store/useCorpusStore';
import { ConceptEditor } from '../CardEditor/ConceptEditor';
import { ConceptNode, type ConceptFlowNode } from './ConceptNode';
import { layoutDagWithElk } from './elkLayout';

const nodeTypes = {
  conceptNode: ConceptNode,
};

function GraphCanvasInner() {
  const dagReport = useCorpusStore((s) => s.dagReport);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const graphViewMode = useCorpusStore((s) => s.graphViewMode);
  const graphDirection = useCorpusStore((s) => s.graphDirection);
  const subtreeHops = useCorpusStore((s) => s.subtreeHops);
  const selectedNodeId = useCorpusStore((s) => s.selectedNodeId);

  const setGraphViewMode = useCorpusStore((s) => s.setGraphViewMode);
  const setGraphDirection = useCorpusStore((s) => s.setGraphDirection);
  const setSubtreeHops = useCorpusStore((s) => s.setSubtreeHops);
  const selectNode = useCorpusStore((s) => s.selectNode);
  const createConcept = useCorpusStore((s) => s.createConcept);

  const { fitView } = useReactFlow();

  const [flowNodes, setFlowNodes] = useState<ConceptFlowNode[]>([]);
  const [flowEdges, setFlowEdges] = useState<Edge[]>([]);
  const [searchTerm, setSearchTerm] = useState('');
  const [searchFocused, setSearchFocused] = useState(false);

  const modifiedConceptIds = useMemo(() => {
    const set = new Set<string>();
    for (const ch of draftChanges) {
      if (ch.cardType === 'concept' && ch.action !== 'deleted') {
        set.add(ch.cardId);
      }
    }
    return set;
  }, [draftChanges]);

  // Determine which nodes are visible in Subtree vs Global mode
  const visibleNodeIds = useMemo(() => {
    const allIds = Object.keys(dagReport.nodes);
    if (graphViewMode === 'global') {
      return new Set(allIds);
    }
    const focus =
      selectedNodeId && dagReport.nodes[selectedNodeId]
        ? selectedNodeId
        : allIds[0];
    if (!focus) return new Set<string>();
    return getSubtreeNodeIds(dagReport, focus, subtreeHops >= 99 ? Infinity : subtreeHops);
  }, [dagReport, graphViewMode, selectedNodeId, subtreeHops]);

  // Run ELK layered DAG layout whenever visible graph topology or direction changes
  useEffect(() => {
    let cancelled = false;

    const rawNodes: ConceptFlowNode[] = Array.from(visibleNodeIds)
      .map((nid) => dagReport.nodes[nid])
      .filter(Boolean)
      .map((node) => ({
        id: node.id,
        type: 'conceptNode',
        position: { x: 0, y: 0 },
        data: {
          id: node.id,
          title: node.title,
          depth: node.depth,
          status: node.status,
          inCycle: node.inCycle,
          isSelected: node.id === selectedNodeId,
          isDraftModified: modifiedConceptIds.has(node.id),
          dependencyCount: node.dependencies.length,
          dependentCount: node.dependents.length,
          direction: graphDirection,
        },
      }));

    const rawEdges: Edge[] = dagReport.edges
      .filter((e) => visibleNodeIds.has(e.source) && visibleNodeIds.has(e.target))
      .map((e) => ({
        id: e.id,
        source: e.source,
        target: e.target,
        animated: e.inCycle,
        style: e.inCycle
          ? { stroke: '#DC2626', strokeWidth: 2.5 }
          : e.isRedLink
            ? { stroke: '#DC2626', strokeWidth: 1.5, strokeDasharray: '5 4' }
            : { stroke: '#64748B', strokeWidth: 1.5 },
        markerEnd: {
          type: MarkerType.ArrowClosed,
          width: 16,
          height: 16,
          color: e.inCycle || e.isRedLink ? '#DC2626' : '#64748B',
        },
      }));

    layoutDagWithElk(rawNodes, rawEdges, graphDirection).then(({ nodes, edges }) => {
      if (cancelled) return;
      setFlowNodes(nodes);
      setFlowEdges(edges);
      requestAnimationFrame(() => {
        fitView({ padding: 0.2, duration: 240 });
      });
    });

    return () => {
      cancelled = true;
    };
  }, [dagReport, visibleNodeIds, selectedNodeId, modifiedConceptIds, graphDirection, fitView]);

  const handleNodeClick: NodeMouseHandler = useCallback(
    (_event, node) => {
      selectNode(node.id, true);
    },
    [selectNode]
  );

  const searchResults = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    const list = Object.values(dagReport.nodes);
    if (!q) return list.slice(0, 8);
    return list
      .filter(
        (n) =>
          n.title.toLowerCase().includes(q) || n.id.toLowerCase().includes(q)
      )
      .slice(0, 10);
  }, [dagReport.nodes, searchTerm]);

  const definedCount = Object.values(dagReport.nodes).filter((n) => !n.isRedLink).length;

  return (
    <div className="relative flex-1 h-full flex flex-col min-w-0 bg-slate-50">
      {/* Workspace Toolbar */}
      <div className="shrink-0 bg-white border-b border-slate-200 px-3 lg:px-4 py-2 flex flex-wrap items-center justify-between gap-2 z-20">
        <div className="flex items-center gap-2 flex-wrap">
          {/* Subtree / Global segmented switch */}
          <div className="inline-flex items-center p-0.5 bg-slate-100 rounded-lg">
            <button
              type="button"
              onClick={() => setGraphViewMode('subtree')}
              className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                graphViewMode === 'subtree'
                  ? 'bg-white text-slate-950 shadow-2xs'
                  : 'text-slate-600 hover:text-slate-900'
              }`}
            >
              局部子树
            </button>
            <button
              type="button"
              onClick={() => setGraphViewMode('global')}
              className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                graphViewMode === 'global'
                  ? 'bg-white text-slate-950 shadow-2xs'
                  : 'text-slate-600 hover:text-slate-900'
              }`}
            >
              全局拓扑
            </button>
          </div>

          {graphViewMode === 'subtree' && (
            <div className="inline-flex items-center p-0.5 bg-slate-100 rounded-lg">
              {[
                { label: '1层', val: 1 },
                { label: '2层', val: 2 },
                { label: '全链', val: 99 },
              ].map((opt) => (
                <button
                  key={opt.val}
                  type="button"
                  onClick={() => setSubtreeHops(opt.val)}
                  className={`px-2 py-1 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                    subtreeHops === opt.val
                      ? 'bg-white text-slate-950 shadow-2xs'
                      : 'text-slate-600 hover:text-slate-900'
                  }`}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          )}

          <button
            type="button"
            onClick={() => setGraphDirection(graphDirection === 'BT' ? 'TB' : 'BT')}
            title="切换拓扑方向"
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 hover:bg-slate-50 rounded-lg transition-colors whitespace-nowrap"
          >
            <ArrowDownUp className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">
              {graphDirection === 'BT' ? '底座沉底 (L0在下)' : '底座置顶 (L0在上)'}
            </span>
          </button>
        </div>

        <div className="flex items-center gap-2">
          {/* Quick Search & Jump */}
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={searchTerm}
              onChange={(e) => setSearchTerm(e.target.value)}
              onFocus={() => setSearchFocused(true)}
              onBlur={() => setTimeout(() => setSearchFocused(false), 160)}
              placeholder="定位概念..."
              className="w-36 sm:w-44 rounded-lg border border-slate-200 bg-slate-50 pl-8 pr-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:bg-white focus:border-blue-600 focus:outline-none"
            />
            {searchFocused && searchResults.length > 0 && (
              <ul className="absolute right-0 top-full mt-1 w-56 rounded-lg border border-slate-200 bg-white shadow-lg divide-y divide-slate-100 z-30 max-h-60 overflow-y-auto">
                {searchResults.map((node) => (
                  <li key={node.id}>
                    <button
                      type="button"
                      onMouseDown={(e) => {
                        e.preventDefault();
                        selectNode(node.id, true);
                        setSearchTerm('');
                        setSearchFocused(false);
                      }}
                      className="w-full px-3 py-2 text-left flex items-center justify-between gap-2 text-xs hover:bg-slate-50"
                    >
                      <span className="font-medium text-slate-900 truncate">{node.title}</span>
                      <span
                        className={`font-mono tabular-nums shrink-0 ${
                          node.isRedLink
                            ? 'text-red-600'
                            : node.status === 'anchor'
                              ? 'text-emerald-700'
                              : 'text-slate-500'
                        }`}
                      >
                        {node.isRedLink ? '红链' : `L${node.depth}`}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <button
            type="button"
            onClick={() => createConcept('新概念')}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-900 bg-white border border-slate-300 hover:bg-slate-50 rounded-lg transition-colors whitespace-nowrap shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>新建概念</span>
          </button>
        </div>
      </div>

      {/* Live Cycle Alert Banner */}
      {dagReport.cycles.length > 0 && (
        <div className="shrink-0 bg-red-600 text-white px-4 py-2.5 flex flex-wrap items-center justify-between gap-2 z-20">
          <div className="flex items-center gap-2 text-xs sm:text-sm font-medium">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            <span>
              严禁循环定义：检测到 {dagReport.cycles.length} 条依赖闭环（
              {dagReport.cycles[0].pathDisplay}），已阻止提交贡献。
            </span>
          </div>
          <button
            type="button"
            onClick={() => selectNode(dagReport.cycles[0].nodeIds[0], true)}
            className="px-2.5 py-1 text-xs font-medium bg-white text-red-700 hover:bg-red-50 rounded-md whitespace-nowrap"
          >
            立即修复闭环
          </button>
        </div>
      )}

      {/* Interactive React Flow Canvas */}
      <div className="flex-1 relative min-h-0">
        <ReactFlow
          nodes={flowNodes}
          edges={flowEdges}
          nodeTypes={nodeTypes}
          onNodeClick={handleNodeClick}
          fitView
          minZoom={0.25}
          maxZoom={1.8}
          proOptions={{ hideAttribution: true }}
        >
          <Background variant={BackgroundVariant.Dots} gap={20} size={1} color="#CBD5E1" />
          <Controls showInteractive={false} />
          <MiniMap
            className="hidden sm:block"
            nodeStrokeWidth={2}
            nodeColor={(n) => {
              const data = n.data as ConceptFlowNode['data'];
              if (data.inCycle || data.status === 'redlink') return '#DC2626';
              if (data.status === 'anchor') return '#15803D';
              return '#1D4ED8';
            }}
          />
        </ReactFlow>

        {/* Quiet unobtrusive topology metadata overlay */}
        <div className="pointer-events-none absolute top-3 left-3 bg-white/90 backdrop-blur-xs border border-slate-200 rounded-lg px-3 py-1.5 text-xs text-slate-600 flex items-center gap-2 tabular-nums">
          <span>概念 {definedCount}</span>
          <span aria-hidden="true">·</span>
          <span>最大深度 L{dagReport.maxDepth}</span>
          <span aria-hidden="true">·</span>
          <span className={dagReport.redLinks.length > 0 ? 'text-red-700 font-medium' : ''}>
            红链 {dagReport.redLinks.length}
          </span>
        </div>
      </div>
    </div>
  );
}

export function GraphWorkbench() {
  const selectedNodeId = useCorpusStore((s) => s.selectedNodeId);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const mobileSheetOpen = useCorpusStore((s) => s.mobileSheetOpen);
  const setMobileSheetOpen = useCorpusStore((s) => s.setMobileSheetOpen);

  const selectedNode = selectedNodeId ? dagReport.nodes[selectedNodeId] : undefined;

  return (
    <div className="flex-1 min-h-0 flex relative overflow-hidden">
      <ReactFlowProvider>
        <GraphCanvasInner />
      </ReactFlowProvider>

      {/* Desktop Docked Right Editor Panel */}
      <aside className="hidden lg:block w-[480px] xl:w-[540px] shrink-0 border-l border-slate-200 h-full overflow-hidden">
        <ConceptEditor />
      </aside>

      {/* Mobile Bottom Sheet Trigger Bar (when sheet is closed & node selected) */}
      {!mobileSheetOpen && selectedNode && (
        <div className="lg:hidden fixed bottom-3 left-3 right-3 z-30">
          <button
            type="button"
            onClick={() => setMobileSheetOpen(true)}
            className="w-full min-h-[48px] px-4 py-2.5 bg-white border border-slate-300 shadow-lg rounded-xl flex items-center justify-between gap-3 text-left"
          >
            <div className="min-w-0">
              <div className="text-[11px] text-slate-500 tabular-nums">
                L{selectedNode.depth} ·{' '}
                {selectedNode.isRedLink
                  ? '待定义红链'
                  : selectedNode.status === 'anchor'
                    ? '观测锚点'
                    : '活跃概念'}
              </div>
              <div className="text-sm font-semibold text-slate-950 truncate">
                {selectedNode.title}
              </div>
            </div>
            <span className="inline-flex items-center gap-1 text-xs font-medium text-blue-700 shrink-0">
              <span>展开编辑</span>
              <ChevronUp className="w-4 h-4" />
            </span>
          </button>
        </div>
      )}

      {/* Mobile Responsive Bottom Sheet Drawer */}
      {mobileSheetOpen && (
        <div className="lg:hidden fixed inset-0 z-40 flex flex-col justify-end bg-slate-950/35">
          <div
            className="flex-1"
            onClick={() => setMobileSheetOpen(false)}
            aria-hidden="true"
          />
          <div className="h-[82vh] bg-white rounded-t-2xl border-t border-slate-200 shadow-2xl overflow-hidden flex flex-col">
            <div className="py-2 flex justify-center shrink-0 border-b border-slate-100">
              <div className="w-10 h-1 rounded-full bg-slate-300" />
            </div>
            <div className="flex-1 min-h-0 overflow-hidden">
              <ConceptEditor onCloseMobile={() => setMobileSheetOpen(false)} />
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
