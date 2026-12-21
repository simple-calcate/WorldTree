import { Handle, Position, type Node, type NodeProps } from '@xyflow/react';
import { AlertTriangle, Anchor, Link2Off } from 'lucide-react';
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
  const sourcePosition = isBT ? Position.Bottom : Position.Top;
  const targetPosition = isBT ? Position.Top : Position.Bottom;

  let containerStyle =
    'bg-white border border-[#cbd5e1] text-[#111c2d] hover:border-[#1b365d]';
  let statusText = '定义概念';
  let badgeStyle = 'bg-[#eff6ff] text-[#1b365d]';

  if (data.inCycle) {
    containerStyle =
      'bg-[#fff1f2] border-[1.5px] border-[#ba1a1a] text-[#be123c] ring-2 ring-[#be123c]/20';
    statusText = '循环闭环';
    badgeStyle = 'bg-[#be123c] text-white';
  } else if (data.status === 'redlink') {
    containerStyle =
      'bg-[#fff1f2] border-[1.5px] border-dashed border-[#be123c] text-[#be123c] hover:bg-[#fff1f2]';
    statusText = '待认领红链';
    badgeStyle = 'bg-[#fff1f2] text-[#be123c] border border-[#be123c]/40';
  } else if (data.status === 'anchor') {
    containerStyle =
      'bg-[#f0fdf4] border border-[#134e4a] text-[#111c2d] hover:border-[#316763]';
    statusText = '观测锚点';
    badgeStyle = 'bg-[#134e4a] text-white';
  }

  if (data.isSelected && !data.inCycle) {
    containerStyle +=
      data.status === 'redlink'
        ? ' ring-2 ring-[#be123c]/35'
        : data.status === 'anchor'
          ? ' ring-2 ring-[#134e4a]/35'
          : ' bg-[#eff6ff] border-[#002046] ring-2 ring-[#1b365d]/30';
  }

  return (
    <div
      className={`w-[196px] rounded-[4px] px-3 py-2.5 transition-colors select-none cursor-pointer ${containerStyle}`}
    >
      <Handle
        type="target"
        position={targetPosition}
        className="!w-2 !h-2 !bg-[#44474e] !border-white"
      />

      <div className="flex items-center justify-between gap-2 text-[11px] leading-none mb-1.5">
        <span
          className={`px-1.5 py-0.5 rounded-[4px] font-mono tabular-nums font-semibold ${badgeStyle}`}
        >
          L{data.depth}
        </span>
        <span className="inline-flex items-center gap-1 whitespace-nowrap font-mono text-[10px] text-[#44474e]">
          {data.inCycle && <AlertTriangle className="w-3 h-3 text-[#ba1a1a] shrink-0" />}
          {!data.inCycle && data.status === 'anchor' && (
            <Anchor className="w-3 h-3 text-[#134e4a] shrink-0" />
          )}
          {!data.inCycle && data.status === 'redlink' && (
            <Link2Off className="w-3 h-3 text-[#be123c] shrink-0" />
          )}
          <span>{statusText}</span>
        </span>
      </div>

      <div className="flex items-baseline justify-between gap-1.5">
        <div className="font-display text-[15px] font-semibold leading-snug truncate">
          {data.title}
        </div>
        {data.isDraftModified && (
          <span className="px-1 py-0.5 rounded-[4px] bg-[#eff6ff] border border-[#1b365d]/25 font-mono text-[10px] text-[#1b365d] font-medium whitespace-nowrap shrink-0">
            草稿
          </span>
        )}
      </div>

      <div className="mt-1.5 pt-1.5 border-t border-[#e2e8f0] flex items-center justify-between gap-1.5 font-mono text-[10px] text-[#44474e] tabular-nums">
        <span>{data.dependencyCount} 依赖</span>
        <span aria-hidden="true">·</span>
        <span>{data.dependentCount} 引用</span>
      </div>

      <Handle
        type="source"
        position={sourcePosition}
        className="!w-2 !h-2 !bg-[#1b365d] !border-white"
      />
    </div>
  );
});
