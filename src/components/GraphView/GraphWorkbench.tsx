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
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Maximize2,
  Minimize2,
  Minus,
  Plus,
  Search,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { getSubtreeNodeIds } from '../../engine/dagEngine';
import { useCorpusStore } from '../../store/useCorpusStore';
import { ConceptEditor } from '../CardEditor/ConceptEditor';
import { ConceptNode, type ConceptFlowNode } from './ConceptNode';
import { layoutDagWithElk } from './elkLayout';

const nodeTypes = {
  conceptNode: ConceptNode,
};

export type SheetSnap = 'peek' | 'half' | 'full';

function GraphCanvasInner({ sheetSnap }: { sheetSnap: SheetSnap }) {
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

  const { fitView, zoomIn, zoomOut } = useReactFlow();

  const [flowNodes, setFlowNodes] = useState<ConceptFlowNode[]>([]);
  const [flowEdges, setFlowEdges] = useState<Edge[]>([]);
  const [searchTerm, setSearchTerm] = useState('');
  const [searchFocused, setSearchFocused] = useState(false);
  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);

  const modifiedConceptIds = useMemo(() => {
    const set = new Set<string>();
    for (const ch of draftChanges) {
      if (ch.cardType === 'concept' && ch.action !== 'deleted') {
        set.add(ch.cardId);
      }
    }
    return set;
  }, [draftChanges]);

  const visibleNodeIds = useMemo(() => {
    const allIds = Object.keys(dagReport.nodes);
    if (graphViewMode === 'global') {
      return new Set(allIds);
    }
    const focus =
      selectedNodeId && dagReport.nodes[selectedNodeId] ? selectedNodeId : allIds[0];
    if (!focus) return new Set<string>();
    return getSubtreeNodeIds(dagReport, focus, subtreeHops >= 99 ? Infinity : subtreeHops);
  }, [dagReport, graphViewMode, selectedNodeId, subtreeHops]);

  useEffect(() => {
    let cancelled = false;
    let rafId: number | null = null;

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
          ? { stroke: '#ba1a1a', strokeWidth: 2.5 }
          : e.isRedLink
            ? { stroke: '#be123c', strokeWidth: 1.5, strokeDasharray: '5 4' }
            : { stroke: '#1b365d', strokeWidth: 1.5 },
        markerEnd: {
          type: MarkerType.ArrowClosed,
          width: 15,
          height: 15,
          color: e.inCycle || e.isRedLink ? '#be123c' : '#1b365d',
        },
      }));

    layoutDagWithElk(rawNodes, rawEdges, graphDirection)
      .then(({ nodes, edges }) => {
        if (cancelled) return;
        setFlowNodes(nodes);
        setFlowEdges(edges);
        rafId = requestAnimationFrame(() => {
          rafId = null;
          if (cancelled) return;
          void fitView({ padding: 0.28, duration: 220 }).catch(() => {});
        });
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
    };
  }, [dagReport, visibleNodeIds, selectedNodeId, modifiedConceptIds, graphDirection, fitView]);

  // Refit viewport cleanly when mobile sheet snap changes
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void fitView({ padding: 0.28, duration: 200 }).catch(() => {});
    }, 180);
    return () => window.clearTimeout(timer);
  }, [sheetSnap, fitView]);

  const searchBlurTimerRef = useRef<number | null>(null);
  useEffect(() => {
    return () => {
      if (searchBlurTimerRef.current !== null) {
        window.clearTimeout(searchBlurTimerRef.current);
        searchBlurTimerRef.current = null;
      }
    };
  }, []);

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
      .filter((n) => n.title.toLowerCase().includes(q) || n.id.toLowerCase().includes(q))
      .slice(0, 10);
  }, [dagReport.nodes, searchTerm]);

  const definedCount = Object.values(dagReport.nodes).filter((n) => !n.isRedLink).length;

  const cycleSubtreeDepth = () => {
    if (graphViewMode === 'global') {
      setGraphViewMode('subtree');
      setSubtreeHops(2);
      return;
    }
    if (subtreeHops === 1) setSubtreeHops(2);
    else if (subtreeHops === 2) setSubtreeHops(99);
    else setSubtreeHops(1);
  };

  const depthBadgeLabel =
    graphViewMode === 'global'
      ? `L${dagReport.maxDepth}`
      : subtreeHops >= 99
        ? '全链'
        : `${subtreeHops}层`;

  return (
    <div
      className={`relative flex-1 ${
        sheetSnap === 'full' ? 'min-h-0' : 'min-h-[120px]'
      } lg:min-h-0 flex flex-col min-w-0 bg-[#f8f6f0] overflow-hidden`}
    >
      {/* Compact Workspace Toolbar */}
      <div className="shrink-0 bg-white border-b border-[#cbd5e1] px-2.5 sm:px-4 py-1.5 flex items-center justify-between gap-1.5 sm:gap-2 z-20 min-w-0">
        <div className="flex items-center gap-1.5 sm:gap-2 min-w-0">
          {/* Subtree / Global segmented switch */}
          <div className="inline-flex items-center p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px] shrink-0">
            <button
              type="button"
              onClick={() => setGraphViewMode('subtree')}
              className={`px-2 sm:px-2.5 py-1 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                graphViewMode === 'subtree'
                  ? 'bg-[#1b365d] text-white'
                  : 'text-[#44474e] hover:text-[#111c2d]'
              }`}
            >
              <span className="sm:hidden">局部</span>
              <span className="hidden sm:inline">局部子树</span>
            </button>
            <button
              type="button"
              onClick={() => setGraphViewMode('global')}
              className={`px-2 sm:px-2.5 py-1 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                graphViewMode === 'global'
                  ? 'bg-[#1b365d] text-white'
                  : 'text-[#44474e] hover:text-[#111c2d]'
              }`}
            >
              <span className="sm:hidden">全局</span>
              <span className="hidden sm:inline">全局拓扑</span>
            </button>
          </div>

          {graphViewMode === 'subtree' && (
            <div className="hidden sm:inline-flex items-center p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px] shrink-0">
              {[
                { label: '1层', val: 1 },
                { label: '2层', val: 2 },
                { label: '全链', val: 99 },
              ].map((opt) => (
                <button
                  key={opt.val}
                  type="button"
                  onClick={() => setSubtreeHops(opt.val)}
                  className={`px-2 py-1 text-xs font-mono font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                    subtreeHops === opt.val
                      ? 'bg-[#eff6ff] text-[#002046] border border-[#1b365d]/30'
                      : 'text-[#44474e] hover:text-[#111c2d]'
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
            className="inline-flex items-center gap-1 px-2 py-1 text-xs font-medium text-[#111c2d] hover:bg-[#eff6ff] border border-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap shrink-0"
          >
            <ArrowDownUp className="w-3.5 h-3.5 text-[#1b365d]" />
            <span className="hidden md:inline">
              {graphDirection === 'BT' ? '底座沉底 (L0在下)' : '底座置顶 (L0在上)'}
            </span>
          </button>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {/* Mobile Search Toggle */}
          <button
            type="button"
            onClick={() => setMobileSearchOpen((v) => !v)}
            aria-label="定位概念"
            className="sm:hidden w-8 h-8 inline-flex items-center justify-center border border-[#cbd5e1] bg-white text-[#111c2d] rounded-[4px]"
          >
            {mobileSearchOpen ? <X className="w-3.5 h-3.5" /> : <Search className="w-3.5 h-3.5" />}
          </button>

          {/* Desktop Quick Search & Jump */}
          <div className="relative hidden sm:block">
            <Search className="w-3.5 h-3.5 text-[#44474e] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={searchTerm}
              onChange={(e) => setSearchTerm(e.target.value)}
              onFocus={() => setSearchFocused(true)}
              onBlur={() => {
                if (searchBlurTimerRef.current !== null) {
                  window.clearTimeout(searchBlurTimerRef.current);
                }
                searchBlurTimerRef.current = window.setTimeout(() => {
                  searchBlurTimerRef.current = null;
                  setSearchFocused(false);
                }, 160);
              }}
              placeholder="定位概念..."
              className="w-40 md:w-48 rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] pl-8 pr-2.5 py-1 text-xs text-[#111c2d] placeholder:text-[#44474e]/70 focus:bg-white focus:border-[#1b365d] focus:outline-none"
            />
            {searchFocused && searchResults.length > 0 && (
              <ul className="absolute right-0 top-full mt-1 w-56 rounded-[8px] border border-[#cbd5e1] bg-white shadow-sm divide-y divide-[#e2e8f0] z-30 max-h-60 overflow-y-auto">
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
                      className="w-full px-3 py-2 text-left flex items-center justify-between gap-2 text-xs hover:bg-[#eff6ff]"
                    >
                      <span className="font-medium text-[#111c2d] truncate">{node.title}</span>
                      <span
                        className={`font-mono tabular-nums shrink-0 ${
                          node.isRedLink
                            ? 'text-[#be123c]'
                            : node.status === 'anchor'
                              ? 'text-[#134e4a]'
                              : 'text-[#1b365d]'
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
            className="inline-flex items-center gap-1 px-2.5 sm:px-3 py-1.5 text-xs font-medium text-[#002046] bg-[#eff6ff] border border-[#1b365d]/30 hover:bg-[#1b365d] hover:text-white rounded-[4px] transition-colors whitespace-nowrap shrink-0"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>新建</span>
            <span className="hidden sm:inline">概念</span>
          </button>
        </div>
      </div>

      {/* Expandable Mobile Search Bar */}
      {mobileSearchOpen && (
        <div className="sm:hidden shrink-0 bg-white border-b border-[#cbd5e1] px-2.5 py-2 z-20 space-y-1.5">
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-[#44474e] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={searchTerm}
              onChange={(e) => setSearchTerm(e.target.value)}
              placeholder="输入概念名称或 ID 快速跳转..."
              autoFocus
              className="w-full rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] pl-8 pr-3 py-1.5 text-xs text-[#111c2d] focus:bg-white focus:border-[#1b365d] focus:outline-none"
            />
          </div>
          {searchResults.length > 0 && (
            <div className="flex flex-wrap gap-1.5 max-h-28 overflow-y-auto">
              {searchResults.slice(0, 6).map((node) => (
                <button
                  key={node.id}
                  type="button"
                  onClick={() => {
                    selectNode(node.id, true);
                    setSearchTerm('');
                    setMobileSearchOpen(false);
                  }}
                  className={`px-2 py-1 rounded-[4px] border text-xs font-medium inline-flex items-center gap-1 ${
                    node.isRedLink
                      ? 'border-[#be123c] bg-[#fff1f2] text-[#be123c]'
                      : node.status === 'anchor'
                        ? 'border-[#134e4a] bg-[#f0fdf4] text-[#134e4a]'
                        : 'border-[#cbd5e1] bg-white text-[#111c2d]'
                  }`}
                >
                  <span>{node.title}</span>
                  <span className="font-mono text-[10px]">
                    {node.isRedLink ? '红链' : `L${node.depth}`}
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>
      )}

      {/* Live Cycle Alert Banner */}
      {dagReport.cycles.length > 0 && (
        <div className="shrink-0 bg-[#fff1f2] border-b border-[#be123c] text-[#be123c] px-3 sm:px-4 py-2 flex flex-wrap items-center justify-between gap-2 z-20">
          <div className="flex items-center gap-2 text-xs font-medium min-w-0">
            <AlertTriangle className="w-4 h-4 shrink-0 text-[#ba1a1a]" />
            <span className="truncate sm:whitespace-normal">
              严禁循环定义：检测到 {dagReport.cycles.length} 条闭环（
              {dagReport.cycles[0].pathDisplay}），已阻止提交。
            </span>
          </div>
          <button
            type="button"
            onClick={() => selectNode(dagReport.cycles[0].nodeIds[0], true)}
            className="px-2.5 py-1 text-xs font-medium bg-[#be123c] text-white hover:bg-[#ba1a1a] rounded-[4px] whitespace-nowrap shrink-0"
          >
            定位修复
          </button>
        </div>
      )}

      {/* Interactive React Flow Dot-Grid Canvas */}
      <div className="flex-1 relative min-h-0 bg-[#f8f6f0]">
        <ReactFlow
          nodes={flowNodes}
          edges={flowEdges}
          nodeTypes={nodeTypes}
          onNodeClick={handleNodeClick}
          fitView
          fitViewOptions={{ padding: 0.28 }}
          minZoom={0.25}
          maxZoom={1.8}
          proOptions={{ hideAttribution: true }}
        >
          <Background variant={BackgroundVariant.Dots} gap={24} size={1.25} color="#cbd5e1" />
          <Controls showInteractive={false} className="hidden lg:flex" />
          <MiniMap
            className="hidden lg:block"
            nodeStrokeWidth={2}
            nodeColor={(n) => {
              const data = n.data as ConceptFlowNode['data'];
              if (data.inCycle || data.status === 'redlink') return '#be123c';
              if (data.status === 'anchor') return '#134e4a';
              return '#1b365d';
            }}
          />
        </ReactFlow>

        {/* Top-left quiet metadata strip */}
        <div className="pointer-events-none absolute top-2.5 left-2.5 bg-white/95 border border-[#cbd5e1] rounded-[4px] px-2.5 py-1 font-mono text-[11px] text-[#44474e] flex items-center gap-1.5 tabular-nums">
          <span>概念 {definedCount}</span>
          <span aria-hidden="true">·</span>
          <span>深度 L{dagReport.maxDepth}</span>
          <span aria-hidden="true">·</span>
          <span className={dagReport.redLinks.length > 0 ? 'text-[#be123c] font-semibold' : ''}>
            红链 {dagReport.redLinks.length}
          </span>
        </div>

        {/* Right-Side Large Touch HUD Controls (Mobile & Tablet < lg) */}
        <div className="lg:hidden absolute right-2.5 top-2.5 flex flex-col gap-1.5 z-10">
          <button
            type="button"
            onClick={() => zoomIn({ duration: 150 })}
            aria-label="放大画布"
            className="w-10 h-10 rounded-[4px] bg-white/95 border border-[#cbd5e1] text-[#111c2d] active:bg-[#eff6ff] flex items-center justify-center"
          >
            <Plus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => zoomOut({ duration: 150 })}
            aria-label="缩小画布"
            className="w-10 h-10 rounded-[4px] bg-white/95 border border-[#cbd5e1] text-[#111c2d] active:bg-[#eff6ff] flex items-center justify-center"
          >
            <Minus className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => fitView({ padding: 0.28, duration: 220 })}
            aria-label="适应屏幕"
            className="w-10 h-10 rounded-[4px] bg-white/95 border border-[#cbd5e1] text-[#111c2d] active:bg-[#eff6ff] flex items-center justify-center"
          >
            <Maximize2 className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={cycleSubtreeDepth}
            title="切换局部层级深度"
            className="w-10 h-10 rounded-[4px] bg-[#1b365d] text-white font-mono text-[11px] font-semibold flex items-center justify-center"
          >
            {depthBadgeLabel}
          </button>
        </div>

        {/* Bottom-Left Compact Single-Line Legend Pill */}
        <div className="pointer-events-none absolute left-2.5 bottom-2.5 z-10 px-2.5 py-1 rounded-[4px] border border-[#cbd5e1] bg-white/95 font-mono text-[10px] text-[#44474e] flex items-center gap-2.5">
          <span className="inline-flex items-center gap-1">
            <span className="w-2 h-2 rounded-full bg-[#134e4a]" />
            <span>L0 锚点</span>
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="w-2 h-2 rounded-full bg-[#1b365d]" />
            <span>L1+ 概念</span>
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="w-2 h-2 rounded-full bg-[#be123c]" />
            <span>红链</span>
          </span>
        </div>
      </div>
    </div>
  );
}

export function GraphWorkbench() {
  const selectedNodeId = useCorpusStore((s) => s.selectedNodeId);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const mobileSheetOpen = useCorpusStore((s) => s.mobileSheetOpen);
  const setMobileSheetOpen = useCorpusStore((s) => s.setMobileSheetOpen);

  const [sheetSnap, setSheetSnap] = useState<SheetSnap>('peek');
  const dragStartYRef = useRef<number | null>(null);

  // Sync external store trigger (selectNode(..., true) / createConcept / claimRedLink)
  useEffect(() => {
    if (mobileSheetOpen) {
      setSheetSnap((prev) => (prev === 'peek' ? 'half' : prev));
    } else {
      setSheetSnap('peek');
    }
  }, [mobileSheetOpen]);

  const setSnap = (next: SheetSnap) => {
    setSheetSnap(next);
    setMobileSheetOpen(next !== 'peek');
  };

  const handleDragStart = (e: React.PointerEvent<HTMLDivElement>) => {
    dragStartYRef.current = e.clientY;
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const handleDragEnd = (e: React.PointerEvent<HTMLDivElement>) => {
    if (dragStartYRef.current === null) return;
    const deltaY = e.clientY - dragStartYRef.current;
    dragStartYRef.current = null;
    if (deltaY < -40) {
      if (sheetSnap === 'peek') setSnap('half');
      else if (sheetSnap === 'half') setSnap('full');
    } else if (deltaY > 40) {
      if (sheetSnap === 'full') setSnap('half');
      else if (sheetSnap === 'half') setSnap('peek');
    }
  };

  const selectedNode = selectedNodeId ? dagReport.nodes[selectedNodeId] : undefined;
  const selectedIssues = selectedNodeId ? validationReport.byCardId[selectedNodeId] || [] : [];
  const selectedErrorCount = selectedIssues.filter((i) => i.severity === 'error').length;

  const sheetHeightClass =
    sheetSnap === 'full' ? 'h-[84%]' : sheetSnap === 'half' ? 'h-[48%]' : 'h-auto';

  return (
    <div className="flex-1 min-h-0 flex flex-col lg:flex-row relative overflow-hidden">
      <ReactFlowProvider>
        <GraphCanvasInner sheetSnap={sheetSnap} />
      </ReactFlowProvider>

      {/* Desktop Docked Right Editor Panel */}
      <aside className="hidden lg:block w-[460px] xl:w-[520px] shrink-0 border-l border-[#cbd5e1] h-full overflow-hidden bg-white">
        <ConceptEditor />
      </aside>

      {/* Mobile 3-Snap Draggable Bottom Sheet (peek / half / full) */}
      <section
        aria-label="移动端概念编辑器抽屉"
        className={`lg:hidden shrink-0 bg-white border-t border-[#cbd5e1] rounded-t-[8px] flex flex-col overflow-hidden transition-[height] duration-200 ${sheetHeightClass}`}
      >
        {/* Drag Handle & Persistent Snap/QA Bar */}
        <div
          onPointerDown={handleDragStart}
          onPointerUp={handleDragEnd}
          className="shrink-0 touch-none select-none cursor-grab active:cursor-grabbing border-b border-[#e2e8f0] bg-white px-3 pt-1.5 pb-2"
        >
          <div className="flex justify-center pb-1.5">
            <div className="w-10 h-1 rounded-full bg-[#cbd5e1]" />
          </div>

          <div className="flex items-center justify-between gap-2 min-w-0">
            <button
              type="button"
              onClick={() => setSnap(sheetSnap === 'peek' ? 'half' : 'peek')}
              className="min-w-0 flex-1 flex items-center gap-2 text-left"
            >
              <span className="px-1.5 py-0.5 rounded-[4px] bg-[#eff6ff] text-[#1b365d] font-mono text-[10px] font-semibold shrink-0 tabular-nums">
                {selectedNode ? `L${selectedNode.depth}` : '--'}
              </span>
              <span className="font-display text-sm font-semibold text-[#111c2d] truncate">
                {selectedNode ? selectedNode.title : '点击画布节点开始编辑'}
              </span>
              {selectedNode && (
                <span
                  className={`inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-[4px] font-mono text-[10px] shrink-0 ${
                    selectedErrorCount > 0 || dagReport.cycles.length > 0
                      ? 'bg-[#fff1f2] text-[#be123c]'
                      : 'bg-[#f0fdf4] text-[#134e4a]'
                  }`}
                >
                  {selectedErrorCount > 0 || dagReport.cycles.length > 0 ? (
                    <>
                      <AlertTriangle className="w-3 h-3" />
                      <span>{selectedErrorCount || dagReport.cycles.length} 项待修</span>
                    </>
                  ) : (
                    <>
                      <CheckCircle2 className="w-3 h-3" />
                      <span>质检通过</span>
                    </>
                  )}
                </span>
              )}
            </button>

            <div className="flex items-center gap-1 shrink-0">
              {sheetSnap === 'peek' ? (
                <button
                  type="button"
                  onClick={() => setSnap('half')}
                  className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-white bg-[#1b365d] rounded-[4px]"
                >
                  <span>编辑</span>
                  <ChevronUp className="w-3.5 h-3.5" />
                </button>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={() => setSnap(sheetSnap === 'full' ? 'half' : 'full')}
                    aria-label={sheetSnap === 'full' ? '切换半屏' : '展开全屏'}
                    className="p-1.5 text-[#44474e] hover:text-[#111c2d] border border-[#cbd5e1] rounded-[4px]"
                  >
                    {sheetSnap === 'full' ? (
                      <Minimize2 className="w-3.5 h-3.5" />
                    ) : (
                      <Maximize2 className="w-3.5 h-3.5" />
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => setSnap('peek')}
                    aria-label="收起编辑器"
                    className="p-1.5 text-[#44474e] hover:text-[#111c2d] border border-[#cbd5e1] rounded-[4px]"
                  >
                    <ChevronDown className="w-3.5 h-3.5" />
                  </button>
                </>
              )}
            </div>
          </div>
        </div>

        {/* Sheet Body */}
        {sheetSnap !== 'peek' && (
          <div className="flex-1 min-h-0 overflow-hidden">
            <ConceptEditor onCloseMobile={() => setSnap('peek')} />
          </div>
        )}
      </section>
    </div>
  );
}
