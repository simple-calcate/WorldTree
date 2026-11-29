import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import { AlertTriangle, Anchor, CircleDashed } from 'lucide-react';
import { memo } from 'react';

export interface ConceptFlowNodeData extends Record<string, unknown> {
  id: string;
  title: string;
  depth: number;
  status: 'active' | 'anchor' | 'redlink';
  inCycle: boolean;
  isSelected: boolean;
  isDraftModified: boolean;
  dependencyCount: number;
  dependentCount: number;
  direction: 'BT' | 'TB';
}

export type ConceptFlowNode = Node<ConceptFlowNodeData, 'conceptNode'>;

export const ConceptNode = memo(function ConceptNode({ data }: NodeProps<ConceptFlowNode>) {
  const isBT = data.direction === 'BT';
  // Edge goes source (upper dependent) -> target (lower dependency)
  // In BT layout, upper concepts sit at the top and dependencies sit below them
  // So source handle exits bottom, target handle enters top (or flipped for TB)
  const sourcePosition = isBT ? Position.Bottom : Position.Top;
  const targetPosition = isBT ? Position.Top : Position.Bottom;

  let containerStyle = 'bg-white border-slate-300 text-slate-900 hover:border-slate-400';
  let statusText = '活跃概念';
  let statusColor = 'text-slate-500';

  if (data.inCycle) {
    containerStyle = 'bg-red-50 border-red-600 text-red-950 ring-2 ring-red-200';
    statusText = '循环依赖';
    statusColor = 'text-red-700 font-medium';
  } else if (data.status === 'redlink') {
    containerStyle =
      'bg-red-50/70 border-dashed border-red-500 text-red-950 hover:bg-red-50';
    statusText = '红链待定义';
    statusColor = 'text-red-700';
  } else if (data.status === 'anchor') {
    containerStyle = 'bg-emerald-50/50 border-emerald-600/60 text-slate-900 hover:border-emerald-700';
    statusText = '观测锚点';
    statusColor = 'text-emerald-800';
  }

  if (data.isSelected && !data.inCycle) {
    containerStyle += ' ring-2 ring-blue-600 border-blue-700';
  }

  return (
    <div
      className={`w-[196px] rounded-lg border px-3.5 py-2.5 transition-all select-none cursor-pointer ${containerStyle}`}
    >
      <Handle
        type="target"
        position={targetPosition}
        className="!w-2 !h-2 !bg-slate-400 !border-white"
      />

      <div className="flex items-center justify-between gap-2 text-[11px] leading-none mb-1.5">
        <span className="font-mono tabular-nums font-medium text-slate-500">
          L{data.depth}
        </span>
        <span className={`inline-flex items-center gap-1 whitespace-nowrap ${statusColor}`}>
          {data.inCycle && <AlertTriangle className="w-3 h-3 shrink-0" />}
          {!data.inCycle && data.status === 'anchor' && <Anchor className="w-3 h-3 shrink-0" />}
          {!data.inCycle && data.status === 'redlink' && (
            <CircleDashed className="w-3 h-3 shrink-0" />
          )}
          <span>{statusText}</span>
        </span>
      </div>

      <div className="flex items-baseline justify-between gap-2">
        <div className="font-display text-sm font-semibold truncate">{data.title}</div>
        {data.isDraftModified && (
          <span className="text-[11px] text-amber-700 font-medium whitespace-nowrap shrink-0">
            草稿
          </span>
        )}
      </div>

      <div className="mt-1.5 pt-1.5 border-t border-slate-200/70 flex items-center gap-1.5 text-[11px] text-slate-500 tabular-nums">
        <span>依赖 {data.dependencyCount}</span>
        <span aria-hidden="true">·</span>
        <span>被引用 {data.dependentCount}</span>
      </div>

      <Handle
        type="source"
        position={sourcePosition}
        className="!w-2 !h-2 !bg-blue-600 !border-white"
      />
    </div>
  );
});
