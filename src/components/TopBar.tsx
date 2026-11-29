import { GitPullRequest } from 'lucide-react';
import { useCorpusStore, type WorkspaceTab } from '../store/useCorpusStore';

const NAV_ITEMS: Array<{ id: WorkspaceTab; label: string }> = [
  { id: 'graph', label: '图谱工作台' },
  { id: 'redlinks', label: '红链任务池' },
  { id: 'logic', label: '逻辑推理库' },
  { id: 'chat', label: '追问助手' },
  { id: 'export', label: '语料导出' },
];

export function TopBar() {
  const activeTab = useCorpusStore((s) => s.activeTab);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const setSubmitModalOpen = useCorpusStore((s) => s.setSubmitModalOpen);

  const redLinkCount = dagReport.redLinks.length;
  const draftCount = draftChanges.length;

  return (
    <header className="shrink-0 bg-white border-b border-slate-200 z-30">
      <div className="flex items-center justify-between gap-4 lg:gap-8 h-14 px-4 lg:px-6">
        {/* Zone 1: Single-element wordmark */}
        <button
          type="button"
          onClick={() => setActiveTab('graph')}
          className="font-display text-base lg:text-lg font-bold tracking-tight text-slate-900 whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-600 rounded"
        >
          概念图谱工坊
        </button>

        {/* Zone 2: Clean single-line text navigation links */}
        <nav
          aria-label="主工作区导航"
          className="hidden md:flex items-center gap-6 h-full"
        >
          {NAV_ITEMS.map((item) => {
            const isActive = activeTab === item.id;
            const suffix =
              item.id === 'redlinks' && redLinkCount > 0 ? ` (${redLinkCount})` : '';
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveTab(item.id)}
                className={`relative h-full inline-flex items-center text-sm font-medium whitespace-nowrap shrink-0 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-600 ${
                  isActive
                    ? 'text-slate-950'
                    : 'text-slate-600 hover:text-slate-900'
                }`}
              >
                <span className="tabular-nums">
                  {item.label}
                  {suffix}
                </span>
                {isActive && (
                  <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-0 right-0 h-0.5 bg-blue-700"
                  />
                )}
              </button>
            );
          })}
        </nav>

        {/* Zone 3: Single primary CTA */}
        <div className="flex items-center shrink-0">
          <button
            type="button"
            onClick={() => setSubmitModalOpen(true)}
            className="inline-flex items-center gap-2 px-4 py-2 text-xs sm:text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 active:bg-blue-900 rounded-lg transition-colors whitespace-nowrap shrink-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:ring-blue-700"
          >
            <GitPullRequest className="w-4 h-4 shrink-0" />
            <span className="tabular-nums">
              {draftCount > 0 ? `一键提交贡献 (${draftCount})` : '一键提交贡献'}
            </span>
          </button>
        </div>
      </div>

      {/* Mobile compact single-row tab strip (keeps total sticky header <= 96px, under 15% of 844px mobile height) */}
      <nav
        aria-label="移动端工作区切换"
        className="flex md:hidden items-center justify-around border-t border-slate-100 px-2 h-10 bg-white overflow-x-auto"
      >
        {NAV_ITEMS.map((item) => {
          const isActive = activeTab === item.id;
          const suffix =
            item.id === 'redlinks' && redLinkCount > 0 ? ` ${redLinkCount}` : '';
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setActiveTab(item.id)}
              className={`relative h-full px-2.5 inline-flex items-center text-xs font-medium whitespace-nowrap shrink-0 transition-colors ${
                isActive ? 'text-blue-700' : 'text-slate-600'
              }`}
            >
              <span className="tabular-nums">
                {item.label}
                {suffix}
              </span>
              {isActive && (
                <span
                  aria-hidden="true"
                  className="absolute bottom-0 left-1 right-1 h-0.5 bg-blue-700"
                />
              )}
            </button>
          );
        })}
      </nav>
    </header>
  );
}
