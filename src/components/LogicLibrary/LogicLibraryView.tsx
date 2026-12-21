import {
  AlertCircle,
  ArrowUpRight,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Code2,
  FileDiff,
  FileText,
  Loader2,
  Plus,
  RotateCcw,
  Trash2,
  Wand2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { requestFieldAssist } from '../../api/aiFieldAssist';
import { diffCardDraftViaBridge, isTauriRuntime } from '../../bridge/tauriBridge';
import { computeLineDiff, type DiffLine } from '../../engine/diff';
import {
  resolveMarkdownCardIdEdit,
  shouldRefreshMarkdownSource,
} from '../../engine/editorSync';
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
  const externalSyncSeq = useCorpusStore((s) => s.externalSyncSeq);

  const selectLogicCard = useCorpusStore((s) => s.selectLogicCard);
  const updateLogicCard = useCorpusStore((s) => s.updateLogicCard);
  const createLogicCard = useCorpusStore((s) => s.createLogicCard);
  const deleteLogicCard = useCorpusStore((s) => s.deleteLogicCard);
  const revertLogicDraft = useCorpusStore((s) => s.revertLogicDraft);
  const selectNode = useCorpusStore((s) => s.selectNode);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);

  const concepts = useCorpusStore((s) => s.concepts);
  const [categoryFilter, setCategoryFilter] = useState<LogicCategory | 'all'>('all');
  const [mode, setMode] = useState<LogicEditorMode>('form');
  const [rawText, setRawText] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [aiBusyField, setAiBusyField] = useState<string | null>(null);
  const [aiError, setAiError] = useState<{ field: string; message: string } | null>(null);
  const [mobileListOpen, setMobileListOpen] = useState(false);
  const [rustDiffLines, setRustDiffLines] = useState<DiffLine[] | null>(null);
  const [idCollisionError, setIdCollisionError] = useState<string | null>(null);
  const [yamlParseError, setYamlParseError] = useState<string | null>(null);

  const isLocalTextareaEditRef = useRef(false);
  const prevCardIdRef = useRef<string | null>(null);
  const lastExternalSyncSeqRef = useRef<number>(externalSyncSeq);
  const isMountedRef = useRef(true);
  const assistSeqRef = useRef(0);
  const assistAbortRef = useRef<AbortController | null>(null);
  const activeCardIdRef = useRef<string | null>(null);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      assistSeqRef.current += 1;
      assistAbortRef.current?.abort();
      assistAbortRef.current = null;
    };
  }, []);

  const filteredCards = useMemo(() => {
    if (categoryFilter === 'all') return logicCards;
    return logicCards.filter((c) => c.category === categoryFilter);
  }, [logicCards, categoryFilter]);

  const activeCard = useMemo(
    () => logicCards.find((c) => c.id === selectedLogicId) || filteredCards[0] || null,
    [logicCards, selectedLogicId, filteredCards]
  );
  activeCardIdRef.current = activeCard?.id ?? null;

  const activeIssues = activeCard ? validationReport.byCardId[activeCard.id] || [] : [];
  const activeDraft = activeCard
    ? draftChanges.find((d) => d.cardType === 'logic' && d.cardId === activeCard.id)
    : undefined;

  useEffect(() => {
    if (!activeCard) {
      if (prevCardIdRef.current !== null) {
        assistSeqRef.current += 1;
        assistAbortRef.current?.abort();
        assistAbortRef.current = null;
        setAiBusyField(null);
      }
      prevCardIdRef.current = null;
      lastExternalSyncSeqRef.current = externalSyncSeq;
      setIdCollisionError(null);
      setYamlParseError(null);
      return;
    }
    const idChanged = prevCardIdRef.current !== activeCard.id;
    const externalChanged = lastExternalSyncSeqRef.current !== externalSyncSeq;
    prevCardIdRef.current = activeCard.id;
    lastExternalSyncSeqRef.current = externalSyncSeq;

    if (idChanged && !isLocalTextareaEditRef.current) {
      assistSeqRef.current += 1;
      assistAbortRef.current?.abort();
      assistAbortRef.current = null;
      setAiBusyField(null);
      setConfirmDelete(false);
      setAiError(null);
      setIdCollisionError(null);
      setYamlParseError(null);
    } else if (externalChanged && !isLocalTextareaEditRef.current) {
      setIdCollisionError(null);
      setYamlParseError(null);
    }

    const isLocalEdit = isLocalTextareaEditRef.current;
    isLocalTextareaEditRef.current = false;

    if (
      shouldRefreshMarkdownSource({
        mode,
        isLocalTextareaEdit: isLocalEdit,
        idChanged,
        externalChanged,
      })
    ) {
      setRawText(serializeLogicMarkdown(activeCard));
    }
  }, [activeCard, externalSyncSeq, mode]);

  useEffect(() => {
    if (mode !== 'diff' || !activeCard || !isTauriRuntime()) {
      setRustDiffLines(null);
      return;
    }
    let cancelled = false;
    diffCardDraftViaBridge(
      'logic',
      activeCard.id,
      baselineLogic[activeCard.id] || '',
      serializeLogicMarkdown(activeCard)
    )
      .then((lines) => {
        if (!cancelled) setRustDiffLines(lines);
      })
      .catch(() => {
        if (!cancelled) setRustDiffLines(null);
      });
    return () => {
      cancelled = true;
    };
  }, [mode, activeCard, baselineLogic]);

  const handleSwitchMode = (nextMode: LogicEditorMode) => {
    setIdCollisionError(null);
    setYamlParseError(null);
    if (activeCard && nextMode === 'markdown') {
      setRawText(serializeLogicMarkdown(activeCard));
    }
    setMode(nextMode);
  };

  const applyLogicPatch = (baseCard: LogicCard, patch: Partial<LogicCard>) => {
    const next: LogicCard = { ...baseCard, ...patch };
    const latestDag = useCorpusStore.getState().dagReport;
    const fullText = [next.premise, ...next.steps, next.conclusion].join('\n');
    const referencedTerms = extractBracketLinks(fullText);
    const resolvedIds = Array.from(
      new Set(
        referencedTerms
          .map((t) => latestDag.termToNodeId[t])
          .filter((id): id is string => Boolean(id))
      )
    );
    if (resolvedIds.length > 0 && patch.relatedConcepts === undefined) {
      next.relatedConcepts = resolvedIds;
    }
    updateLogicCard(baseCard.id, next);
  };

  const patchCard = (patch: Partial<LogicCard>) => {
    if (!activeCard) return;
    const latest =
      useCorpusStore.getState().logicCards.find((l) => l.id === activeCard.id) || activeCard;
    applyLogicPatch(latest, patch);
  };

  const runLogicFieldAssist = async <T,>(
    fieldKey: string,
    assistType: Parameters<typeof requestFieldAssist>[0],
    payload: Record<string, unknown>,
    buildPatch: (latestCard: LogicCard, res: T) => Partial<LogicCard> | null,
    fallbackErrMsg: string
  ) => {
    if (!activeCard) return;
    const targetCardId = activeCard.id;
    assistAbortRef.current?.abort();
    const controller = new AbortController();
    assistAbortRef.current = controller;
    const seq = ++assistSeqRef.current;

    setAiBusyField(fieldKey);
    setAiError(null);
    try {
      const res = await requestFieldAssist<T>(assistType, payload, {
        signal: controller.signal,
      });
      if (
        !isMountedRef.current ||
        controller.signal.aborted ||
        assistSeqRef.current !== seq ||
        activeCardIdRef.current !== targetCardId
      ) {
        return;
      }
      const latestCard = useCorpusStore
        .getState()
        .logicCards.find((l) => l.id === targetCardId);
      if (!latestCard) return;
      const patch = buildPatch(latestCard, res);
      if (patch) {
        applyLogicPatch(latestCard, patch);
      }
    } catch (err) {
      if (
        controller.signal.aborted ||
        !isMountedRef.current ||
        assistSeqRef.current !== seq ||
        activeCardIdRef.current !== targetCardId
      ) {
        return;
      }
      setAiError({
        field: fieldKey,
        message: err instanceof Error ? err.message : fallbackErrMsg,
      });
    } finally {
      if (isMountedRef.current && assistSeqRef.current === seq) {
        if (assistAbortRef.current === controller) {
          assistAbortRef.current = null;
        }
        setAiBusyField(null);
      }
    }
  };

  const handleRawMarkdownChange = (nextMd: string) => {
    if (!activeCard) return;
    isLocalTextareaEditRef.current = true;
    setRawText(nextMd);
    let parsed: LogicCard;
    try {
      parsed = parseLogicMarkdown(nextMd, activeCard.id);
      setYamlParseError(null);
    } catch (err) {
      setYamlParseError(err instanceof Error ? err.message : 'YAML 头信息解析失败');
      return;
    }
    const { nextCard, collidingId } = resolveMarkdownCardIdEdit({
      activeId: activeCard.id,
      parsed,
      existingCards: logicCards,
    });
    if (collidingId) {
      setIdCollisionError(
        `已存在 ID 为「${collidingId}」的逻辑推理卡片，当前暂保留原 ID「${activeCard.id}」，请继续输入或改用其他 ID。`
      );
    } else {
      setIdCollisionError(null);
    }
    updateLogicCard(activeCard.id, nextCard);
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
      ? rustDiffLines ??
        computeLineDiff(baselineLogic[activeCard.id] || '', serializeLogicMarkdown(activeCard))
      : [];

  return (
    <div className="flex-1 min-h-0 flex flex-col lg:flex-row overflow-hidden bg-[#f9f9ff]">
      {/* Mobile Compact Question Picker Bar */}
      <div className="lg:hidden shrink-0 bg-white border-b border-[#cbd5e1] px-3 py-2 flex items-center justify-between gap-2">
        <button
          type="button"
          onClick={() => setMobileListOpen((v) => !v)}
          className="min-w-0 flex-1 flex items-center gap-2 text-left"
        >
          <span className="px-1.5 py-0.5 rounded-[4px] bg-[#eff6ff] text-[#1b365d] font-mono text-[11px] font-semibold shrink-0 tabular-nums">
            {filteredCards.length} 题
          </span>
          <span className="text-sm font-semibold text-[#111c2d] truncate">
            {activeCard ? activeCard.title : '选择推理题'}
          </span>
          {mobileListOpen ? (
            <ChevronUp className="w-4 h-4 text-[#44474e] shrink-0" />
          ) : (
            <ChevronDown className="w-4 h-4 text-[#44474e] shrink-0" />
          )}
        </button>

        <button
          type="button"
          onClick={() => {
            createLogicCard();
            setMobileListOpen(false);
          }}
          className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-white bg-[#1b365d] rounded-[4px] shrink-0 whitespace-nowrap"
        >
          <Plus className="w-3.5 h-3.5" />
          <span>新建</span>
        </button>
      </div>

      {/* Left List Sidebar (Collapsible on mobile, docked on lg+) */}
      <aside
        className={`${
          mobileListOpen ? 'flex max-h-64' : 'hidden'
        } lg:flex lg:w-80 xl:w-96 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-[#cbd5e1] flex-col lg:max-h-none`}
      >
        <div className="p-3.5 sm:p-4 border-b border-[#cbd5e1] space-y-2.5 shrink-0">
          <div className="hidden lg:flex items-center justify-between gap-2">
            <div>
              <h1 className="font-display text-base font-bold text-[#111c2d]">
                逻辑与复杂推理库
              </h1>
              <p className="text-xs text-[#44474e] mt-0.5 tabular-nums">
                共 {logicCards.length} 道显式分步推导题
              </p>
            </div>
            <button
              type="button"
              onClick={() => createLogicCard()}
              className="inline-flex items-center gap-1 px-3 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] transition-colors whitespace-nowrap"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>新建推理题</span>
            </button>
          </div>

          <select
            value={categoryFilter}
            onChange={(e) => setCategoryFilter(e.target.value as LogicCategory | 'all')}
            aria-label="按推理类别筛选"
            className="w-full rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] px-3 py-1.5 text-xs text-[#111c2d] focus:border-[#1b365d] focus:bg-white focus:outline-none"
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

        <ul className="flex-1 overflow-y-auto divide-y divide-[#e2e8f0]">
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
                  onClick={() => {
                    selectLogicCard(card.id);
                    setMobileListOpen(false);
                  }}
                  className={`w-full px-4 py-3 text-left transition-colors ${
                    isSelected ? 'bg-[#eff6ff]' : 'hover:bg-[#f9f9ff]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-2 text-[11px] text-[#44474e]">
                    <span>{LOGIC_CATEGORY_LABELS[card.category]}</span>
                    <span className="font-mono tabular-nums">
                      {hasErr ? (
                        <span className="text-[#be123c] font-semibold">校验未过</span>
                      ) : isDraft ? (
                        <span className="text-[#1b365d] font-semibold">草稿</span>
                      ) : (
                        <span>{card.steps.filter((s) => s.trim()).length} 步</span>
                      )}
                    </span>
                  </div>
                  <div
                    className={`mt-1 font-display text-sm font-semibold truncate ${
                      isSelected ? 'text-[#002046]' : 'text-[#111c2d]'
                    }`}
                  >
                    {card.title || '未命名推理题'}
                  </div>
                  <p className="mt-0.5 text-xs text-[#44474e] line-clamp-1">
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
            <p className="text-sm font-medium text-[#111c2d]">暂无选中的逻辑推理卡片</p>
            <button
              type="button"
              onClick={() => createLogicCard()}
              className="mt-3 inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px]"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>创建第一道逻辑推理题</span>
            </button>
          </div>
        ) : (
          <>
            {/* Editor Header */}
            <div className="px-4 py-3 border-b border-[#cbd5e1] shrink-0 flex flex-wrap items-center justify-between gap-2.5">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-1.5 font-mono text-[11px] text-[#44474e]">
                  <span>{LOGIC_CATEGORY_LABELS[activeCard.category]}</span>
                  <span aria-hidden="true">·</span>
                  <span className="truncate">logic/{activeCard.id}.md</span>
                </div>
                <h2 className="mt-0.5 font-display text-lg font-bold text-[#111c2d] truncate">
                  {activeCard.title || '未命名推理题'}
                </h2>
              </div>

              <div className="flex flex-wrap items-center gap-2 max-w-full">
                <div className="inline-flex items-center p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px]">
                  <button
                    type="button"
                    onClick={() => handleSwitchMode('form')}
                    className={`inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                      mode === 'form'
                        ? 'bg-[#1b365d] text-white'
                        : 'text-[#44474e] hover:text-[#111c2d]'
                    }`}
                  >
                    <FileText className="w-3.5 h-3.5" />
                    <span className="sm:hidden">表单</span>
                    <span className="hidden sm:inline">引导式表单</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleSwitchMode('markdown')}
                    className={`inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                      mode === 'markdown'
                        ? 'bg-[#1b365d] text-white'
                        : 'text-[#44474e] hover:text-[#111c2d]'
                    }`}
                  >
                    <Code2 className="w-3.5 h-3.5" />
                    <span className="sm:hidden">源码</span>
                    <span className="hidden sm:inline">Markdown 源码</span>
                  </button>
                  {activeDraft && (
                    <button
                      type="button"
                      onClick={() => handleSwitchMode('diff')}
                      className={`inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                        mode === 'diff'
                          ? 'bg-[#1b365d] text-white'
                          : 'text-[#44474e] hover:text-[#111c2d]'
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
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#44474e] hover:text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] whitespace-nowrap"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    <span>撤销</span>
                  </button>
                )}
              </div>
            </div>

            {/* Live Validation Strip */}
            <div className="px-4 py-2 border-b border-[#cbd5e1] bg-[#f9f9ff] shrink-0 space-y-1.5">
              {yamlParseError && (
                <div
                  role="alert"
                  className="flex items-start justify-between gap-2 rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-2.5 py-1.5 text-xs text-[#be123c]"
                >
                  <div className="flex items-start gap-2 min-w-0">
                    <AlertCircle className="w-3.5 h-3.5 text-[#ba1a1a] shrink-0 mt-0.5" />
                    <p className="font-medium leading-snug break-words">{yamlParseError}</p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setYamlParseError(null)}
                    aria-label="关闭 YAML 解析错误提示"
                    className="p-0.5 text-[#be123c] hover:bg-[#be123c]/10 rounded-[4px] shrink-0"
                  >
                    <X className="w-3 h-3" />
                  </button>
                </div>
              )}
              {idCollisionError && (
                <div
                  role="alert"
                  className="flex items-start justify-between gap-2 rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-2.5 py-1.5 text-xs text-[#be123c]"
                >
                  <div className="flex items-start gap-2 min-w-0">
                    <AlertCircle className="w-3.5 h-3.5 text-[#ba1a1a] shrink-0 mt-0.5" />
                    <p className="font-medium leading-snug break-words">{idCollisionError}</p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setIdCollisionError(null)}
                    aria-label="关闭 ID 冲突提示"
                    className="p-0.5 text-[#be123c] hover:bg-[#be123c]/10 rounded-[4px] shrink-0"
                  >
                    <X className="w-3 h-3" />
                  </button>
                </div>
              )}
              {activeIssues.length === 0 ? (
                <div className="flex items-center gap-2 text-xs text-[#134e4a]">
                  <CheckCircle2 className="w-4 h-4 text-[#134e4a] shrink-0" />
                  <span>逻辑卡片结构完整：包含明确前提、分步 CoT 推导链与结论。</span>
                </div>
              ) : (
                <div className="space-y-1.5">
                  {activeIssues.map((issue) => (
                    <div
                      key={issue.id}
                      className="flex items-center gap-2 rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-2.5 py-1.5 text-xs text-[#be123c]"
                    >
                      <AlertCircle className="w-3.5 h-3.5 text-[#ba1a1a] shrink-0" />
                      <span>{issue.message}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Editor Content */}
            <div className="flex-1 overflow-y-auto p-4 sm:p-6">
              {mode === 'markdown' ? (
                <textarea
                  value={rawText}
                  onChange={(e) => handleRawMarkdownChange(e.target.value)}
                  spellCheck={false}
                  className="w-full min-h-[420px] rounded-[4px] border border-[#cbd5e1] bg-[#111c2d] text-[#f9f9ff] font-mono text-xs leading-relaxed p-4 focus:outline-none focus:ring-2 focus:ring-[#1b365d]"
                />
              ) : mode === 'diff' ? (
                <div className="rounded-[4px] border border-[#cbd5e1] overflow-hidden font-mono text-xs">
                  {diffLines.map((line, idx) => (
                    <div
                      key={idx}
                      className={`px-3 py-0.5 whitespace-pre-wrap break-all ${
                        line.type === 'added'
                          ? 'bg-[#f0fdf4] text-[#134e4a]'
                          : line.type === 'removed'
                            ? 'bg-[#fff1f2] text-[#be123c] line-through'
                            : 'bg-white text-[#44474e]'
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
                <div className="max-w-3xl space-y-5">
                  {/* Meta */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3.5">
                    <div className="sm:col-span-2">
                      <label className="block text-xs font-medium text-[#111c2d] mb-1">
                        推理题标题
                      </label>
                      <input
                        type="text"
                        value={activeCard.title}
                        onChange={(e) => patchCard({ title: e.target.value })}
                        className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-2 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none focus:ring-2 focus:ring-[#eff6ff]"
                      />
                    </div>
                    <div>
                      <label className="block text-xs font-medium text-[#111c2d] mb-1">
                        推理分类
                      </label>
                      <select
                        value={activeCard.category}
                        onChange={(e) =>
                          patchCard({ category: e.target.value as LogicCategory })
                        }
                        className="w-full rounded-[4px] border border-[#cbd5e1] bg-white px-3 py-2 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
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
                    <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                      <label className="text-xs font-semibold text-[#111c2d]">
                        题目与前提（必填 · 支持{' '}
                        <code className="font-mono text-[#1b365d]">[[</code> 引用库内概念）
                      </label>
                      <button
                        type="button"
                        disabled={aiBusyField !== null}
                        onClick={async () => {
                          await runLogicFieldAssist<{ text: string }>(
                            'premise',
                            'logic_premise',
                            {
                              title: activeCard.title,
                              category: LOGIC_CATEGORY_LABELS[activeCard.category],
                              premise: activeCard.premise,
                              existingConcepts: concepts.map((c) => c.title),
                            },
                            (_latestCard, res) => (res.text ? { premise: res.text } : null),
                            'AI 生成题目与前提失败'
                          );
                        }}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                      >
                        {aiBusyField === 'premise' ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <Wand2 className="w-3.5 h-3.5" />
                        )}
                        <span>
                          {aiBusyField === 'premise'
                            ? '生成中...'
                            : activeCard.premise.trim()
                              ? 'AI 优化前提'
                              : 'AI 生成题目前提'}
                        </span>
                      </button>
                    </div>
                    {aiError?.field === 'premise' && (
                      <p className="mb-1.5 text-xs text-[#be123c]">{aiError.message}</p>
                    )}
                    <BracketAutocompleteTextarea
                      value={activeCard.premise}
                      onChange={(premise) => patchCard({ premise })}
                      rows={3}
                      placeholder="清晰陈述事实前提与待推导问题..."
                    />
                  </div>

                  {/* Explicit Step-by-Step CoT */}
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <label className="text-xs font-semibold text-[#111c2d]">
                        显式分步推导（必填 · 至少 2 步）
                      </label>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <button
                          type="button"
                          disabled={aiBusyField !== null}
                          onClick={async () => {
                            if (!activeCard.premise.trim()) {
                              setAiError({
                                field: 'steps',
                                message: '请先填写或生成「题目与前提」，再生成分步推导。',
                              });
                              return;
                            }
                            await runLogicFieldAssist<{ steps: string[] }>(
                              'steps',
                              'logic_steps',
                              {
                                title: activeCard.title,
                                category: LOGIC_CATEGORY_LABELS[activeCard.category],
                                premise: activeCard.premise,
                                existingConcepts: concepts.map((c) => c.title),
                              },
                              (_latestCard, res) => (res.steps?.length ? { steps: res.steps } : null),
                              'AI 生成分步推导失败'
                            );
                          }}
                          className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                        >
                          {aiBusyField === 'steps' ? (
                            <Loader2 className="w-3.5 h-3.5 animate-spin" />
                          ) : (
                            <Wand2 className="w-3.5 h-3.5" />
                          )}
                          <span>{aiBusyField === 'steps' ? '推导中...' : 'AI 生成分步推导'}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => patchCard({ steps: [...activeCard.steps, ''] })}
                          className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] whitespace-nowrap"
                        >
                          <Plus className="w-3.5 h-3.5" />
                          <span>追加步骤</span>
                        </button>
                      </div>
                    </div>
                    {aiError?.field === 'steps' && (
                      <p className="text-xs text-[#be123c]">{aiError.message}</p>
                    )}

                    <div className="space-y-2.5">
                      {activeCard.steps.map((step, idx) => (
                        <div key={idx} className="flex items-start gap-2">
                          <span className="mt-2 font-mono text-xs font-semibold text-[#44474e] w-5 shrink-0 tabular-nums">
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
                              className="mt-2 p-1 text-[#44474e] hover:text-[#be123c] rounded-[4px]"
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
                    <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                      <label className="text-xs font-semibold text-[#111c2d]">结论（必填）</label>
                      <button
                        type="button"
                        disabled={aiBusyField !== null}
                        onClick={async () => {
                          if (!activeCard.premise.trim()) {
                            setAiError({
                              field: 'conclusion',
                              message: '请先填写「题目与前提」及分步推导，再生成结论。',
                            });
                            return;
                          }
                          await runLogicFieldAssist<{ text: string }>(
                            'conclusion',
                            'logic_conclusion',
                            {
                              title: activeCard.title,
                              premise: activeCard.premise,
                              steps: activeCard.steps.filter((s) => s.trim()),
                            },
                            (_latestCard, res) => (res.text ? { conclusion: res.text } : null),
                            'AI 总结结论失败'
                          );
                        }}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                      >
                        {aiBusyField === 'conclusion' ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <Wand2 className="w-3.5 h-3.5" />
                        )}
                        <span>{aiBusyField === 'conclusion' ? '生成中...' : 'AI 总结结论'}</span>
                      </button>
                    </div>
                    {aiError?.field === 'conclusion' && (
                      <p className="mb-1.5 text-xs text-[#be123c]">{aiError.message}</p>
                    )}
                    <BracketAutocompleteTextarea
                      value={activeCard.conclusion}
                      onChange={(conclusion) => patchCard({ conclusion })}
                      rows={2}
                      placeholder="依据上述分步推导得出严格结论..."
                    />
                  </div>

                  {/* Referenced Concepts quick jump */}
                  {referencedTerms.length > 0 && (
                    <div className="pt-4 border-t border-[#e2e8f0] flex flex-wrap items-center gap-x-2.5 gap-y-1.5 text-xs">
                      <span className="text-[#44474e]">关联概念：</span>
                      {referencedTerms.map((term) => {
                        const isDefined = Boolean(dagReport.termToNodeId[term]);
                        return (
                          <button
                            key={term}
                            type="button"
                            onClick={() => jumpToConcept(term)}
                            className={`inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-[4px] font-mono text-[11px] hover:underline ${
                              isDefined
                                ? 'bg-[#eff6ff] text-[#1b365d] border border-[#1b365d]/20'
                                : 'bg-[#fff1f2] text-[#be123c] border border-dashed border-[#be123c]'
                            }`}
                          >
                            <span>
                              [[{term}]]{!isDefined ? '（红链）' : ''}
                            </span>
                            <ArrowUpRight className="w-3 h-3" />
                          </button>
                        );
                      })}
                    </div>
                  )}

                  {/* Delete */}
                  <div className="pt-4 border-t border-[#e2e8f0] flex items-center justify-between gap-2">
                    <span className="text-xs font-mono text-[#44474e]">ID: {activeCard.id}</span>
                    {!confirmDelete ? (
                      <button
                        type="button"
                        onClick={() => setConfirmDelete(true)}
                        className="inline-flex items-center gap-1 text-xs font-medium text-[#44474e] hover:text-[#be123c]"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                        <span>删除此推理卡片</span>
                      </button>
                    ) : (
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => setConfirmDelete(false)}
                          className="text-xs text-[#44474e] hover:text-[#111c2d]"
                        >
                          取消
                        </button>
                        <button
                          type="button"
                          onClick={() => deleteLogicCard(activeCard.id)}
                          className="px-2.5 py-1 text-xs font-medium text-white bg-[#be123c] hover:bg-[#ba1a1a] rounded-[4px]"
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
