import { ArrowUpRight, CheckCircle2, Plus, Search } from 'lucide-react';
import { useMemo, useState } from 'react';
import { useCorpusStore } from '../../store/useCorpusStore';

export function RedLinkPoolView() {
  const dagReport = useCorpusStore((s) => s.dagReport);
  const claimRedLink = useCorpusStore((s) => s.claimRedLink);
  const selectNode = useCorpusStore((s) => s.selectNode);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);
  const selectLogicCard = useCorpusStore((s) => s.selectLogicCard);

  const [query, setQuery] = useState('');

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return dagReport.redLinks;
    return dagReport.redLinks.filter(
      (rl) =>
        rl.term.toLowerCase().includes(q) ||
        rl.citedByConcepts.some((c) => c.title.toLowerCase().includes(q)) ||
        rl.citedByLogic.some((l) => l.title.toLowerCase().includes(q))
    );
  }, [dagReport.redLinks, query]);

  const handleJumpConcept = (conceptId: string) => {
    selectNode(conceptId, true);
    setActiveTab('graph');
  };

  const handleJumpLogic = (logicId: string) => {
    selectLogicCard(logicId);
    setActiveTab('logic');
  };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto bg-[#f9f9ff]">
      <div className="max-w-5xl mx-auto px-3 sm:px-6 py-5 sm:py-8 space-y-5">
        {/* Header & Search */}
        <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-3">
          <div>
            <h1 className="font-display text-xl sm:text-2xl font-bold text-[#111c2d]">
              待认领红链任务池
            </h1>
            <p className="mt-1 text-xs sm:text-sm text-[#44474e] max-w-2xl leading-relaxed">
              所有被 <code className="font-mono text-[#be123c]">[[词条]]</code>{' '}
              引用但尚未创建独立卡片的概念都会自动汇入此处，按被引用次数降序排列。认领任意词条即可直接补全定义并让图谱层级动态沉底。
            </p>
          </div>
          <div className="relative w-full sm:w-64 shrink-0">
            <Search className="w-4 h-4 text-[#44474e] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索红链词条或引用来源..."
              className="w-full rounded-[4px] border border-[#cbd5e1] bg-white pl-9 pr-3 py-2 text-sm text-[#111c2d] placeholder:text-[#44474e]/70 focus:border-[#1b365d] focus:outline-none focus:ring-2 focus:ring-[#eff6ff]"
            />
          </div>
        </div>

        {/* Summary Strip */}
        <div className="bg-white border border-[#cbd5e1] rounded-[4px] px-4 py-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs sm:text-sm tabular-nums">
          <div>
            <span className="text-[#44474e]">待定义红链总数</span>
            <span className="ml-2 font-mono font-semibold text-[#be123c]">
              {dagReport.redLinks.length}
            </span>
          </div>
          <span aria-hidden="true" className="text-[#cbd5e1]">
            |
          </span>
          <div>
            <span className="text-[#44474e]">总计缺失引用</span>
            <span className="ml-2 font-mono font-semibold text-[#111c2d]">
              {dagReport.redLinks.reduce((acc, r) => acc + r.citationCount, 0)}
            </span>
          </div>
          <span aria-hidden="true" className="text-[#cbd5e1]">
            |
          </span>
          <div>
            <span className="text-[#44474e]">最大拓扑深度</span>
            <span className="ml-2 font-mono font-semibold text-[#1b365d]">
              L{dagReport.maxDepth}
            </span>
          </div>
        </div>

        {/* Task Pool Table / List */}
        {filtered.length === 0 ? (
          <div className="bg-white border border-[#cbd5e1] rounded-[4px] p-8 sm:p-10 text-center">
            <CheckCircle2 className="w-8 h-8 text-[#134e4a] mx-auto" />
            <p className="mt-3 text-base font-semibold text-[#111c2d]">
              {dagReport.redLinks.length === 0
                ? '当前语料库已无未定义的红链词条'
                : '未找到匹配的红链词条'}
            </p>
            <p className="mt-1 text-sm text-[#44474e]">
              {dagReport.redLinks.length === 0
                ? '所有被引用的底层依赖概念均已建立独立卡片或落地为观测锚点。'
                : '请尝试清空筛选关键词。'}
            </p>
          </div>
        ) : (
          <div className="bg-white border border-[#cbd5e1] rounded-[4px] overflow-hidden divide-y divide-[#e2e8f0]">
            {filtered.map((entry, idx) => (
              <div
                key={entry.term}
                className="p-4 sm:px-5 sm:py-4 flex flex-col sm:flex-row sm:items-center justify-between gap-3 hover:bg-[#f9f9ff] transition-colors"
              >
                <div className="min-w-0 space-y-1.5">
                  <div className="flex flex-wrap items-baseline gap-x-2.5 gap-y-1">
                    <span className="font-mono text-xs text-[#44474e] tabular-nums">
                      {String(idx + 1).padStart(2, '0')}
                    </span>
                    <h2 className="font-display text-base font-bold text-[#be123c]">
                      {entry.term}
                    </h2>
                    <span className="font-mono text-xs text-[#44474e] tabular-nums">
                      被引用 {entry.citationCount} 次 · L0
                    </span>
                  </div>

                  <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 text-xs text-[#44474e] pl-0 sm:pl-6">
                    <span className="text-[#44474e]/80">引用来源：</span>
                    {entry.citedByConcepts.map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => handleJumpConcept(c.id)}
                        className="inline-flex items-center gap-0.5 text-[#1b365d] hover:underline"
                      >
                        <span>
                          {c.title}
                          {c.inDefinition ? '（定义）' : '（例证/追问）'}
                        </span>
                        <ArrowUpRight className="w-3 h-3" />
                      </button>
                    ))}
                    {entry.citedByLogic.map((l) => (
                      <button
                        key={l.id}
                        type="button"
                        onClick={() => handleJumpLogic(l.id)}
                        className="inline-flex items-center gap-0.5 text-[#1b365d] hover:underline"
                      >
                        <span>{l.title}（推理题）</span>
                        <ArrowUpRight className="w-3 h-3" />
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 shrink-0 sm:pl-4">
                  <button
                    type="button"
                    onClick={() => handleJumpConcept(entry.nodeId)}
                    className="px-3 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] bg-white hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    图谱中查看
                  </button>
                  <button
                    type="button"
                    onClick={() => claimRedLink(entry.term)}
                    className="inline-flex items-center gap-1 px-3.5 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    <span>认领并定义</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
