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
    <div className="flex-1 min-h-0 overflow-y-auto bg-slate-50">
      <div className="max-w-5xl mx-auto px-4 sm:px-6 py-6 sm:py-8 space-y-6">
        {/* Header & Search */}
        <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
          <div>
            <h1 className="font-display text-xl sm:text-2xl font-bold text-slate-950">
              待认领红链任务池
            </h1>
            <p className="mt-1 text-sm text-slate-600 max-w-2xl leading-relaxed">
              所有被 <code className="font-mono text-slate-800">[[词条]]</code> 引用但尚未创建独立卡片的概念都会自动汇入此处，按被引用次数降序排列。认领任意词条即可直接补全定义并让图谱层级动态沉底。
            </p>
          </div>
          <div className="relative w-full sm:w-64 shrink-0">
            <Search className="w-4 h-4 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索红链词条或引用来源..."
              className="w-full rounded-lg border border-slate-200 bg-white pl-9 pr-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100"
            />
          </div>
        </div>

        {/* Summary Strip */}
        <div className="bg-white border border-slate-200 rounded-xl px-5 py-3.5 flex flex-wrap items-center gap-x-6 gap-y-2 text-sm tabular-nums">
          <div>
            <span className="text-slate-500">待定义红链总数</span>
            <span className="ml-2 font-mono font-semibold text-red-700">
              {dagReport.redLinks.length}
            </span>
          </div>
          <span aria-hidden="true" className="text-slate-300">
            |
          </span>
          <div>
            <span className="text-slate-500">总计缺失引用次数</span>
            <span className="ml-2 font-mono font-semibold text-slate-900">
              {dagReport.redLinks.reduce((acc, r) => acc + r.citationCount, 0)}
            </span>
          </div>
          <span aria-hidden="true" className="text-slate-300">
            |
          </span>
          <div>
            <span className="text-slate-500">当前图谱最大拓扑深度</span>
            <span className="ml-2 font-mono font-semibold text-slate-900">
              L{dagReport.maxDepth}
            </span>
          </div>
        </div>

        {/* Task Pool Table / List */}
        {filtered.length === 0 ? (
          <div className="bg-white border border-slate-200 rounded-xl p-10 text-center">
            <CheckCircle2 className="w-8 h-8 text-emerald-600 mx-auto" />
            <p className="mt-3 text-base font-semibold text-slate-900">
              {dagReport.redLinks.length === 0
                ? '当前语料库已无未定义的红链词条'
                : '未找到匹配的红链词条'}
            </p>
            <p className="mt-1 text-sm text-slate-500">
              {dagReport.redLinks.length === 0
                ? '所有被引用的底层依赖概念均已建立独立卡片或落地为观测锚点。'
                : '请尝试清空筛选关键词。'}
            </p>
          </div>
        ) : (
          <div className="bg-white border border-slate-200 rounded-xl overflow-hidden divide-y divide-slate-200">
            {filtered.map((entry, idx) => (
              <div
                key={entry.term}
                className="p-4 sm:px-5 sm:py-4 flex flex-col sm:flex-row sm:items-center justify-between gap-4 hover:bg-slate-50/70 transition-colors"
              >
                <div className="min-w-0 space-y-1.5">
                  <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
                    <span className="font-mono text-xs text-slate-400 tabular-nums">
                      {String(idx + 1).padStart(2, '0')}
                    </span>
                    <h2 className="font-display text-base font-bold text-red-900">
                      {entry.term}
                    </h2>
                    <span className="text-xs text-slate-500 tabular-nums">
                      被引用 {entry.citationCount} 次 · 临时层级 L0
                    </span>
                  </div>

                  <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-slate-600 pl-0 sm:pl-7">
                    <span className="text-slate-400">引用来源：</span>
                    {entry.citedByConcepts.map((c) => (
                      <button
                        key={c.id}
                        type="button"
                        onClick={() => handleJumpConcept(c.id)}
                        className="inline-flex items-center gap-0.5 text-slate-700 hover:text-blue-700 hover:underline"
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
                        className="inline-flex items-center gap-0.5 text-slate-700 hover:text-blue-700 hover:underline"
                      >
                        <span>{l.title}（推理题）</span>
                        <ArrowUpRight className="w-3 h-3" />
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex items-center gap-2 shrink-0 sm:pl-4">
                  <button
                    type="button"
                    onClick={() => handleJumpConcept(entry.nodeId)}
                    className="px-3 py-2 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 hover:bg-white rounded-lg transition-colors whitespace-nowrap"
                  >
                    图谱中查看
                  </button>
                  <button
                    type="button"
                    onClick={() => claimRedLink(entry.term)}
                    className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-lg transition-colors whitespace-nowrap"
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
