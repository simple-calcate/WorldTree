import {
  BookOpen,
  CheckCircle2,
  Download,
  GitPullRequest,
  Link2Off,
  MessageSquare,
  Network,
  AlertTriangle,
} from 'lucide-react';
import { useCorpusStore, type WorkspaceTab } from '../store/useCorpusStore';

const NAV_ITEMS: Array<{
  id: WorkspaceTab;
  label: string;
  shortLabel: string;
  icon: typeof Network;
}> = [
  { id: 'graph', label: '图谱工作台', shortLabel: '图谱', icon: Network },
  { id: 'redlinks', label: '红链任务池', shortLabel: '红链', icon: Link2Off },
  { id: 'logic', label: '逻辑推理库', shortLabel: '推理', icon: BookOpen },
  { id: 'chat', label: '追问助手', shortLabel: '助手', icon: MessageSquare },
  { id: 'export', label: '语料导出', shortLabel: '导出', icon: Download },
];

export function TopBar() {
  const activeTab = useCorpusStore((s) => s.activeTab);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const setSubmitModalOpen = useCorpusStore((s) => s.setSubmitModalOpen);

  const redLinkCount = dagReport.redLinks.length;
  const cycleCount = dagReport.cycles.length;
  const draftCount = draftChanges.length;

  return (
    <header className="shrink-0 bg-white border-b border-[#cbd5e1] z-30 pt-safe">
      <div className="flex items-center justify-between gap-2 sm:gap-4 lg:gap-8 h-12 sm:h-14 px-3 sm:px-4 lg:px-6 min-w-0">
        {/* Zone 1: Archival Wordmark + Acyclic Pill */}
        <div className="flex items-center gap-2 min-w-0">
          <button
            type="button"
            onClick={() => setActiveTab('graph')}
            className="font-display text-base sm:text-lg font-bold tracking-tight text-[#002046] whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#1b365d] rounded-[4px]"
          >
            WorldTree
            <span className="hidden sm:inline text-[#44474e] font-normal"> · 概念图谱工坊</span>
          </button>

          <span
            className={`inline-flex items-center gap-1 px-1.5 py-0.5 rounded-[4px] font-mono text-[11px] font-medium whitespace-nowrap shrink-0 border ${
              cycleCount > 0
                ? 'bg-[#fff1f2] border-[#be123c] text-[#be123c]'
                : 'bg-[#f0fdf4] border-[#134e4a]/30 text-[#134e4a]'
            }`}
          >
            {cycleCount > 0 ? (
              <>
                <AlertTriangle className="w-3 h-3 shrink-0" />
                <span>{cycleCount} 闭环</span>
              </>
            ) : (
              <>
                <CheckCircle2 className="w-3 h-3 shrink-0" />
                <span>无环</span>
              </>
            )}
          </span>
        </div>

        {/* Zone 2: Desktop Single-line Navigation */}
        <nav aria-label="主工作区导航" className="hidden md:flex items-center gap-6 h-full">
          {NAV_ITEMS.map((item) => {
            const isActive = activeTab === item.id;
            const suffix =
              item.id === 'redlinks' && redLinkCount > 0 ? ` (${redLinkCount})` : '';
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveTab(item.id)}
                className={`relative h-full inline-flex items-center text-sm font-medium whitespace-nowrap shrink-0 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#1b365d] ${
                  isActive
                    ? 'text-[#002046] font-semibold'
                    : 'text-[#44474e] hover:text-[#111c2d]'
                }`}
              >
                <span className="tabular-nums">
                  {item.label}
                  {suffix}
                </span>
                {isActive && (
                  <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-0 right-0 h-0.5 bg-[#1b365d]"
                  />
                )}
              </button>
            );
          })}
        </nav>

        {/* Zone 3: Primary CTA */}
        <div className="flex items-center shrink-0">
          <button
            type="button"
            onClick={() => setSubmitModalOpen(true)}
            className="inline-flex items-center gap-1.5 px-2.5 sm:px-3.5 py-1.5 sm:py-2 text-xs sm:text-sm font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-offset-1 focus-visible:ring-[#1b365d]"
          >
            <GitPullRequest className="w-3.5 h-3.5 sm:w-4 sm:h-4 shrink-0" />
            <span className="tabular-nums sm:hidden">
              {draftCount > 0 ? `提交 (${draftCount})` : '提交 PR'}
            </span>
            <span className="tabular-nums hidden sm:inline">
              {draftCount > 0 ? `一键提交贡献 (${draftCount})` : '一键提交贡献'}
            </span>
          </button>
        </div>
      </div>
    </header>
  );
}

export function MobileBottomNav() {
  const activeTab = useCorpusStore((s) => s.activeTab);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);
  const redLinkCount = useCorpusStore((s) => s.dagReport.redLinks.length);

  return (
    <nav
      aria-label="移动端工作区导航"
      className="flex md:hidden shrink-0 items-stretch bg-white border-t border-[#cbd5e1] pb-safe z-30"
    >
      {NAV_ITEMS.map((item) => {
        const Icon = item.icon;
        const isActive = activeTab === item.id;
        return (
          <button
            key={item.id}
            type="button"
            onClick={() => setActiveTab(item.id)}
            className={`relative flex-1 min-w-0 py-1.5 px-1 flex flex-col items-center justify-center gap-0.5 transition-colors ${
              isActive
                ? 'text-[#002046] font-semibold bg-[#eff6ff]/60'
                : 'text-[#44474e] hover:text-[#111c2d]'
            }`}
          >
            {isActive && (
              <span
                aria-hidden="true"
                className="absolute top-0 left-2 right-2 h-0.5 bg-[#1b365d]"
              />
            )}
            <div className="relative">
              <Icon className="w-4 h-4 shrink-0" />
              {item.id === 'redlinks' && redLinkCount > 0 && (
                <span className="absolute -top-1.5 -right-2.5 px-1 min-w-[14px] h-[14px] rounded-[4px] bg-[#be123c] text-white font-mono text-[9px] leading-[14px] text-center tabular-nums">
                  {redLinkCount}
                </span>
              )}
            </div>
            <span className="text-[11px] leading-tight truncate max-w-full">
              {item.shortLabel}
            </span>
          </button>
        );
      })}
    </nav>
  );
}
