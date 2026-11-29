import {
  AlertCircle,
  ArrowUpRight,
  CheckCircle2,
  Code2,
  FileDiff,
  FileText,
  Plus,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { computeLineDiff } from '../../engine/diff';
import {
  extractBracketLinks,
  parseLogicMarkdown,
  serializeLogicMarkdown,
} from '../../engine/parser';
import {
  LOGIC_CATEGORY_LABELS,
  type LogicCard,
  type LogicCategory,
} from '../../engine/types';
import { useCorpusStore } from '../../store/useCorpusStore';
import { BracketAutocompleteTextarea } from '../BracketAutocompleteTextarea';

type LogicEditorMode = 'form' | 'markdown' | 'diff';

export function LogicLibraryView() {
  const logicCards = useCorpusStore((s) => s.logicCards);
  const selectedLogicId = useCorpusStore((s) => s.selectedLogicId);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const baselineLogic = useCorpusStore((s) => s.baselineLogic);
  const draftChanges = useCorpusStore((s) => s.draftChanges);

  const selectLogicCard = useCorpusStore((s) => s.selectLogicCard);
  const updateLogicCard = useCorpusStore((s) => s.updateLogicCard);
  const createLogicCard = useCorpusStore((s) => s.createLogicCard);
  const deleteLogicCard = useCorpusStore((s) => s.deleteLogicCard);
  const revertLogicDraft = useCorpusStore((s) => s.revertLogicDraft);
  const selectNode = useCorpusStore((s) => s.selectNode);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);

  const [categoryFilter, setCategoryFilter] = useState<LogicCategory | 'all'>('all');
  const [mode, setMode] = useState<LogicEditorMode>('form');
  const [rawText, setRawText] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);

  const filteredCards = useMemo(() => {
    if (categoryFilter === 'all') return logicCards;
    return logicCards.filter((c) => c.category === categoryFilter);
  }, [logicCards, categoryFilter]);

  const activeCard = useMemo(
    () => logicCards.find((c) => c.id === selectedLogicId) || filteredCards[0] || null,
    [logicCards, selectedLogicId, filteredCards]
  );

  const activeIssues = activeCard ? validationReport.byCardId[activeCard.id] || [] : [];
  const activeDraft = activeCard
    ? draftChanges.find((d) => d.cardType === 'logic' && d.cardId === activeCard.id)
    : undefined;

  useEffect(() => {
    if (activeCard) {
      setRawText(serializeLogicMarkdown(activeCard));
      setConfirmDelete(false);
    }
  }, [activeCard?.id]);

  const handleSwitchMode = (nextMode: LogicEditorMode) => {
    if (activeCard && nextMode === 'markdown') {
      setRawText(serializeLogicMarkdown(activeCard));
    }
    setMode(nextMode);
  };

  const patchCard = (patch: Partial<LogicCard>) => {
    if (!activeCard) return;
    const next: LogicCard = { ...activeCard, ...patch };
    // Auto-sync relatedConcepts IDs from [[...]] references when editing guided form
    const fullText = [next.premise, ...next.steps, next.conclusion].join('\n');
    const referencedTerms = extractBracketLinks(fullText);
    const resolvedIds = Array.from(
      new Set(
        referencedTerms
          .map((t) => dagReport.termToNodeId[t])
          .filter((id): id is string => Boolean(id))
      )
    );
    if (resolvedIds.length > 0 && patch.relatedConcepts === undefined) {
      next.relatedConcepts = resolvedIds;
    }
    updateLogicCard(activeCard.id, next);
  };

  const handleRawMarkdownChange = (nextMd: string) => {
    if (!activeCard) return;
    setRawText(nextMd);
    const parsed = parseLogicMarkdown(nextMd, activeCard.id);
    if (!parsed.id.trim()) parsed.id = activeCard.id;
    updateLogicCard(activeCard.id, parsed);
  };

  const referencedTerms = useMemo(() => {
    if (!activeCard) return [];
    return extractBracketLinks(
      [activeCard.premise, ...activeCard.steps, activeCard.conclusion].join('\n')
    );
  }, [activeCard]);

  const jumpToConcept = (term: string) => {
    const resolved = dagReport.termToNodeId[term] || `redlink:${term}`;
    selectNode(resolved, true);
    setActiveTab('graph');
  };

  const diffLines =
    activeCard && mode === 'diff'
      ? computeLineDiff(baselineLogic[activeCard.id] || '', serializeLogicMarkdown(activeCard))
      : [];

  return (
    <div className="flex-1 min-h-0 flex flex-col lg:flex-row overflow-hidden bg-slate-50">
      {/* Left List Sidebar */}
      <aside className="w-full lg:w-80 xl:w-96 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-slate-200 flex flex-col max-h-64 lg:max-h-none">
        <div className="p-4 border-b border-slate-200 space-y-3 shrink-0">
          <div className="flex items-center justify-between gap-2">
            <div>
              <h1 className="font-display text-base font-bold text-slate-950">
                逻辑与复杂推理库
              </h1>
              <p className="text-xs text-slate-500 mt-0.5 tabular-nums">
                共 {logicCards.length} 道显式分步推导题
              </p>
            </div>
            <button
              type="button"
              onClick={() => createLogicCard()}
              className="inline-flex items-center gap-1 px-3 py-1.5 text-xs font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-lg transition-colors whitespace-nowrap"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>新建推理题</span>
            </button>
          </div>

          <select
            value={categoryFilter}
            onChange={(e) => setCategoryFilter(e.target.value as LogicCategory | 'all')}
            aria-label="按推理类别筛选"
            className="w-full rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-700 focus:border-blue-600 focus:bg-white focus:outline-none"
          >
            <option value="all">全部推理类型（{logicCards.length}）</option>
            {(Object.keys(LOGIC_CATEGORY_LABELS) as LogicCategory[]).map((cat) => (
              <option key={cat} value={cat}>
                {LOGIC_CATEGORY_LABELS[cat]}（
                {logicCards.filter((c) => c.category === cat).length}）
              </option>
            ))}
          </select>
        </div>

        <ul className="flex-1 overflow-y-auto divide-y divide-slate-100">
          {filteredCards.map((card) => {
            const isSelected = activeCard?.id === card.id;
            const hasErr = (validationReport.byCardId[card.id] || []).some(
              (i) => i.severity === 'error'
            );
            const isDraft = draftChanges.some(
              (d) => d.cardType === 'logic' && d.cardId === card.id
            );

            return (
              <li key={card.id}>
                <button
                  type="button"
                  onClick={() => selectLogicCard(card.id)}
                  className={`w-full px-4 py-3 text-left transition-colors ${
                    isSelected ? 'bg-blue-50/70' : 'hover:bg-slate-50'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2 text-[11px] text-slate-500">
                    <span>{LOGIC_CATEGORY_LABELS[card.category]}</span>
                    <span className="tabular-nums">
                      {hasErr ? (
                        <span className="text-red-600 font-medium">校验未过</span>
                      ) : isDraft ? (
                        <span className="text-amber-700 font-medium">草稿</span>
                      ) : (
                        <span>{card.steps.filter((s) => s.trim()).length} 步推导</span>
                      )}
                    </span>
                  </div>
                  <div
                    className={`mt-1 text-sm font-semibold truncate ${
                      isSelected ? 'text-blue-950' : 'text-slate-900'
                    }`}
                  >
                    {card.title || '未命名推理题'}
                  </div>
                  <p className="mt-1 text-xs text-slate-500 line-clamp-1">
                    {card.premise || '待填写题目与前提...'}
                  </p>
                </button>
              </li>
            );
          })}
        </ul>
      </aside>

      {/* Right Editor Area */}
      <main className="flex-1 min-h-0 flex flex-col overflow-hidden bg-white">
        {!activeCard ? (
          <div className="flex-1 flex flex-col items-center justify-center p-8 text-center">
            <p className="text-sm font-medium text-slate-900">暂无选中的逻辑推理卡片</p>
            <button
              type="button"
              onClick={() => createLogicCard()}
              className="mt-3 inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-lg"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>创建第一道逻辑推理题</span>
            </button>
          </div>
        ) : (
          <>
            {/* Editor Header */}
            <div className="px-5 py-3.5 border-b border-slate-200 shrink-0 flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-xs text-slate-500">
                  <span>{LOGIC_CATEGORY_LABELS[activeCard.category]}</span>
                  <span aria-hidden="true">·</span>
                  <span className="font-mono">logic/{activeCard.id}.md</span>
                </div>
                <h2 className="mt-0.5 font-display text-lg font-bold text-slate-950 truncate">
                  {activeCard.title || '未命名推理题'}
                </h2>
              </div>

              <div className="flex items-center gap-2">
                <div className="inline-flex items-center p-0.5 bg-slate-100 rounded-lg">
                  <button
                    type="button"
                    onClick={() => handleSwitchMode('form')}
                    className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                      mode === 'form'
                        ? 'bg-white text-slate-950 shadow-2xs'
                        : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    <FileText className="w-3.5 h-3.5" />
                    <span>引导式表单</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSwitchMode('markdown')}
                    className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                      mode === 'markdown'
                        ? 'bg-white text-slate-950 shadow-2xs'
                        : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    <Code2 className="w-3.5 h-3.5" />
                    <span>Markdown 源码</span>
                  </button>
                  {activeDraft && (
                    <button
                      type="button"
                      onClick={() => handleSwitchMode('diff')}
                      className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                        mode === 'diff'
                          ? 'bg-white text-slate-950 shadow-2xs'
                          : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      <FileDiff className="w-3.5 h-3.5" />
                      <span>对比</span>
                    </button>
                  )}
                </div>

                {activeDraft && (
                  <button
                    type="button"
                    onClick={() => revertLogicDraft(activeCard.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:text-slate-950 hover:bg-slate-100 rounded-md"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    <span>撤销</span>
                  </button>
                )}
              </div>
            </div>

            {/* Live Validation Strip */}
            <div className="px-5 py-2.5 border-b border-slate-200 bg-slate-50/70 shrink-0">
              {activeIssues.length === 0 ? (
                <div className="flex items-center gap-2 text-xs text-emerald-800">
                  <CheckCircle2 className="w-4 h-4 text-emerald-600 shrink-0" />
                  <span>逻辑卡片结构完整：包含明确前提、分步 CoT 推导链与结论。</span>
                </div>
              ) : (
                <div className="space-y-1.5">
                  {activeIssues.map((issue) => (
                    <div
                      key={issue.id}
                      className="flex items-center gap-2 rounded-md border border-red-200 bg-red-50 px-2.5 py-1.5 text-xs text-red-900"
                    >
                      <AlertCircle className="w-3.5 h-3.5 text-red-600 shrink-0" />
                      <span>{issue.message}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Editor Content */}
            <div className="flex-1 overflow-y-auto p-5 sm:p-6">
              {mode === 'markdown' ? (
                <textarea
                  value={rawText}
                  onChange={(e) => handleRawMarkdownChange(e.target.value)}
                  spellCheck={false}
                  className="w-full min-h-[480px] rounded-lg border border-slate-200 bg-slate-950 text-slate-100 font-mono text-xs leading-relaxed p-4 focus:outline-none focus:ring-2 focus:ring-blue-600"
                />
              ) : mode === 'diff' ? (
                <div className="rounded-lg border border-slate-200 overflow-hidden font-mono text-xs">
                  {diffLines.map((line, idx) => (
                    <div
                      key={idx}
                      className={`px-3 py-0.5 whitespace-pre-wrap break-all ${
                        line.type === 'added'
                          ? 'bg-emerald-50 text-emerald-950'
                          : line.type === 'removed'
                            ? 'bg-red-50 text-red-950 line-through'
                            : 'bg-white text-slate-600'
                      }`}
                    >
                      <span className="inline-block w-4 select-none opacity-60">
                        {line.type === 'added' ? '+' : line.type === 'removed' ? '-' : ' '}
                      </span>
                      {line.text || ' '}
                    </div>
                  ))}
                </div>
              ) : (
                <div className="max-w-3xl space-y-6">
                  {/* Meta */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
                    <div className="sm:col-span-2">
                      <label className="block text-xs font-medium text-slate-700 mb-1">
                        推理题标题
                      </label>
                      <input
                        type="text"
                        value={activeCard.title}
                        onChange={(e) => patchCard({ title: e.target.value })}
                        className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-medium text-slate-700 mb-1">
                        推理分类
                      </label>
                      <select
                        value={activeCard.category}
                        onChange={(e) =>
                          patchCard({ category: e.target.value as LogicCategory })
                        }
                        className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none"
                      >
                        {(Object.keys(LOGIC_CATEGORY_LABELS) as LogicCategory[]).map((cat) => (
                          <option key={cat} value={cat}>
                            {LOGIC_CATEGORY_LABELS[cat]}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>

                  {/* Premise */}
                  <div>
                    <label className="block text-xs font-semibold text-slate-800 mb-1.5">
                      题目与前提（支持 <code className="font-mono text-blue-700">[[</code> 引用库内概念）
                    </label>
                    <BracketAutocompleteTextarea
                      value={activeCard.premise}
                      onChange={(premise) => patchCard({ premise })}
                      rows={3}
                      placeholder="清晰陈述事实前提与待推导问题..."
                    />
                  </div>

                  {/* Explicit Step-by-Step CoT */}
                  <div className="space-y-3">
                    <div className="flex items-center justify-between">
                      <label className="text-xs font-semibold text-slate-800">
                        显式分步推导（至少 2 步）
                      </label>
                      <button
                        type="button"
                        onClick={() => patchCard({ steps: [...activeCard.steps, ''] })}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 border border-blue-200 hover:bg-blue-50 rounded-md"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        <span>追加推导步骤</span>
                      </button>
                    </div>

                    <div className="space-y-2.5">
                      {activeCard.steps.map((step, idx) => (
                        <div key={idx} className="flex items-start gap-2.5">
                          <span className="mt-2 font-mono text-xs font-semibold text-slate-400 w-5 shrink-0 tabular-nums">
                            {idx + 1}.
                          </span>
                          <div className="flex-1 min-w-0">
                            <BracketAutocompleteTextarea
                              value={step}
                              onChange={(val) => {
                                const nextSteps = [...activeCard.steps];
                                nextSteps[idx] = val;
                                patchCard({ steps: nextSteps });
                              }}
                              rows={2}
                              placeholder={`第 ${idx + 1} 步逻辑推演...`}
                            />
                          </div>
                          {activeCard.steps.length > 1 && (
                            <button
                              type="button"
                              onClick={() =>
                                patchCard({
                                  steps: activeCard.steps.filter((_, i) => i !== idx),
                                })
                              }
                              aria-label="删除步骤"
                              className="mt-2 p-1 text-slate-400 hover:text-red-600 rounded"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>

                  {/* Conclusion */}
                  <div>
                    <label className="block text-xs font-semibold text-slate-800 mb-1.5">
                      结论
                    </label>
                    <BracketAutocompleteTextarea
                      value={activeCard.conclusion}
                      onChange={(conclusion) => patchCard({ conclusion })}
                      rows={2}
                      placeholder="依据上述分步推导得出严格结论..."
                    />
                  </div>

                  {/* Referenced Concepts quick jump */}
                  {referencedTerms.length > 0 && (
                    <div className="pt-4 border-t border-slate-100 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-xs">
                      <span className="text-slate-500">本题关联的库内概念：</span>
                      {referencedTerms.map((term) => {
                        const isDefined = Boolean(dagReport.termToNodeId[term]);
                        return (
                          <button
                            key={term}
                            type="button"
                            onClick={() => jumpToConcept(term)}
                            className={`inline-flex items-center gap-0.5 hover:underline font-medium ${
                              isDefined ? 'text-blue-700' : 'text-red-700'
                            }`}
                          >
                            <span>
                              {term}
                              {!isDefined ? '（红链）' : ''}
                            </span>
                            <ArrowUpRight className="w-3 h-3" />
                          </button>
                        );
                      })}
                    </div>
                  )}

                  {/* Delete */}
                  <div className="pt-4 border-t border-slate-100 flex items-center justify-between">
                    <span className="text-xs font-mono text-slate-400">ID: {activeCard.id}</span>
                    {!confirmDelete ? (
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(true)}
                        className="inline-flex items-center gap-1 text-xs font-medium text-slate-500 hover:text-red-700"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        <span>删除此推理卡片</span>
                      </button>
                    ) : (
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => setConfirmDelete(false)}
                          className="text-xs text-slate-500 hover:text-slate-800"
                        >
                          取消
                        </button>
                        <button
                          type="button"
                          onClick={() => deleteLogicCard(activeCard.id)}
                          className="px-2.5 py-1 text-xs font-medium text-white bg-red-600 hover:bg-red-700 rounded-md"
                        >
                          确认删除
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              )}
            </div>
          </>
        )}
      </main>
    </div>
  );
}
