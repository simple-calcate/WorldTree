import {
  AlertCircle,
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  Code2,
  FileDiff,
  FileText,
  Info,
  Loader2,
  MessageSquarePlus,
  Plus,
  RotateCcw,
  Trash2,
  Wand2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { requestFieldAssist } from '../../api/aiFieldAssist';
import { diffCardDraftViaBridge, isTauriRuntime } from '../../bridge/tauriBridge';
import { getRedLinkTerm, isRedLinkNodeId } from '../../engine/dagEngine';
import { computeLineDiff, type DiffLine } from '../../engine/diff';
import {
  checkCardIdCollision,
  resolveMarkdownCardIdEdit,
  shouldRefreshMarkdownSource,
} from '../../engine/editorSync';
import {
  extractBracketLinks,
  parseConceptMarkdown,
  serializeConceptMarkdown,
} from '../../engine/parser';
import {
  DIALOGUE_TYPE_DESCRIPTIONS,
  DIALOGUE_TYPE_LABELS,
  type BoundaryExample,
  type ConceptCard,
  type DialogueBranch,
  type DialogueType,
} from '../../engine/types';
import { useCorpusStore } from '../../store/useCorpusStore';
import { BracketAutocompleteTextarea } from '../BracketAutocompleteTextarea';

interface ConceptEditorProps {
  onCloseMobile?: () => void;
}

type EditorMode = 'form' | 'markdown' | 'diff';

export function ConceptEditor({ onCloseMobile }: ConceptEditorProps) {
  const selectedNodeId = useCorpusStore((s) => s.selectedNodeId);
  const concepts = useCorpusStore((s) => s.concepts);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const baselineConcepts = useCorpusStore((s) => s.baselineConcepts);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const externalSyncSeq = useCorpusStore((s) => s.externalSyncSeq);

  const selectNode = useCorpusStore((s) => s.selectNode);
  const updateConcept = useCorpusStore((s) => s.updateConcept);
  const claimRedLink = useCorpusStore((s) => s.claimRedLink);
  const deleteConcept = useCorpusStore((s) => s.deleteConcept);
  const revertConceptDraft = useCorpusStore((s) => s.revertConceptDraft);
  const createConcept = useCorpusStore((s) => s.createConcept);

  const [mode, setMode] = useState<EditorMode>('form');
  const [rawText, setRawText] = useState('');
  const [draftId, setDraftId] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [aiBusyField, setAiBusyField] = useState<string | null>(null);
  const [aiError, setAiError] = useState<{ field: string; message: string } | null>(null);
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

  const isRedLink = selectedNodeId ? isRedLinkNodeId(selectedNodeId) : false;
  const redLinkTerm = isRedLink && selectedNodeId ? getRedLinkTerm(selectedNodeId) : '';
  const redLinkEntry = useMemo(
    () => (isRedLink ? dagReport.redLinks.find((r) => r.term === redLinkTerm) : undefined),
    [dagReport.redLinks, isRedLink, redLinkTerm]
  );

  const card = useMemo(
    () => (!isRedLink && selectedNodeId ? concepts.find((c) => c.id === selectedNodeId) : undefined),
    [concepts, isRedLink, selectedNodeId]
  );
  activeCardIdRef.current = card?.id ?? null;

  const nodeInfo = selectedNodeId ? dagReport.nodes[selectedNodeId] : undefined;
  const cardIssues = card ? validationReport.byCardId[card.id] || [] : [];
  const cardDraftChange = card
    ? draftChanges.find((d) => d.cardType === 'concept' && d.cardId === card.id)
    : undefined;

  useEffect(() => {
    if (!card) {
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
    const idChanged = prevCardIdRef.current !== card.id;
    const externalChanged = lastExternalSyncSeqRef.current !== externalSyncSeq;
    prevCardIdRef.current = card.id;
    lastExternalSyncSeqRef.current = externalSyncSeq;

    if (idChanged) {
      assistSeqRef.current += 1;
      assistAbortRef.current?.abort();
      assistAbortRef.current = null;
      setAiBusyField(null);
      setDraftId(card.id);
      if (!isLocalTextareaEditRef.current) {
        setConfirmDelete(false);
        setAiError(null);
        setIdCollisionError(null);
        setYamlParseError(null);
      }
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
      setRawText(serializeConceptMarkdown(card));
    }
  }, [card, externalSyncSeq, mode]);

  useEffect(() => {
    if (mode !== 'diff' || !card) {
      setRustDiffLines(null);
      return;
    }
    if (!isTauriRuntime()) {
      setRustDiffLines(null);
      return;
    }
    let cancelled = false;
    diffCardDraftViaBridge(
      'concept',
      card.id,
      baselineConcepts[card.id] || '',
      serializeConceptMarkdown(card)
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
  }, [mode, card, baselineConcepts]);

  const handleSwitchMode = (nextMode: EditorMode) => {
    setIdCollisionError(null);
    setYamlParseError(null);
    if (card && nextMode === 'markdown') {
      setRawText(serializeConceptMarkdown(card));
    }
    setMode(nextMode);
  };

  if (!selectedNodeId) {
    return (
      <div className="h-full flex flex-col items-center justify-center p-8 text-center bg-white">
        <p className="text-sm font-medium text-[#111c2d]">未选中任何概念节点</p>
        <p className="mt-1.5 text-xs text-[#44474e] max-w-xs leading-relaxed">
          点击图谱中的任意节点查看或实时编辑定义；也可以直接创建新的概念卡片。
        </p>
        <button
          type="button"
          onClick={() => createConcept('新概念')}
          className="mt-4 inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] transition-colors"
        >
          <Plus className="w-3.5 h-3.5" />
          <span>新建概念卡片</span>
        </button>
      </div>
    );
  }

  if (isRedLink) {
    return (
      <div className="h-full flex flex-col bg-white overflow-hidden">
        <div className="px-4 py-3 border-b border-[#cbd5e1] flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5 font-mono text-[11px] text-[#be123c]">
              <span>待定义红链词条</span>
              <span aria-hidden="true">·</span>
              <span className="tabular-nums">层级 L0</span>
              {redLinkEntry && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="tabular-nums">被引用 {redLinkEntry.citationCount} 次</span>
                </>
              )}
            </div>
            <h2 className="mt-1 font-display text-lg font-bold text-[#111c2d] truncate">
              {redLinkTerm}
            </h2>
          </div>
          {onCloseMobile && (
            <button
              type="button"
              onClick={onCloseMobile}
              aria-label="关闭面板"
              className="p-1.5 text-[#44474e] hover:text-[#111c2d] rounded-[4px] hover:bg-[#f9f9ff]"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="flex-1 overflow-y-auto p-4 sm:p-5 space-y-5">
          <div className="rounded-[4px] border-[1.5px] border-dashed border-[#be123c] bg-[#fff1f2] p-4">
            <p className="text-sm font-semibold text-[#be123c]">该词条尚未创建概念卡片</p>
            <p className="mt-1.5 text-xs text-[#44474e] leading-relaxed">
              其他卡片使用 <code className="font-mono text-[#be123c]">[[{redLinkTerm}]]</code>{' '}
              引用了该词条。在它被定义之前，图谱将其作为临时叶子节点（L0）展示。认领后即可补全直白定义、观测判据或向下拆解依赖。
            </p>
            <button
              type="button"
              onClick={() => claimRedLink(redLinkTerm)}
              className="mt-4 w-full sm:w-auto inline-flex items-center justify-center gap-2 px-4 py-2 text-sm font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] transition-colors"
            >
              <Plus className="w-4 h-4" />
              <span>认领并创建「{redLinkTerm}」卡片</span>
            </button>
          </div>

          {redLinkEntry && redLinkEntry.citedByConcepts.length > 0 && (
            <div>
              <h3 className="text-xs font-semibold text-[#44474e] mb-2">
                引用该词条的概念卡片（{redLinkEntry.citedByConcepts.length}）
              </h3>
              <ul className="divide-y divide-[#e2e8f0] border border-[#cbd5e1] rounded-[4px] overflow-hidden">
                {redLinkEntry.citedByConcepts.map((ref) => (
                  <li key={ref.id}>
                    <button
                      type="button"
                      onClick={() => selectNode(ref.id)}
                      className="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left hover:bg-[#eff6ff] transition-colors"
                    >
                      <span className="text-sm font-medium text-[#111c2d]">{ref.title}</span>
                      <span className="inline-flex items-center gap-1 text-xs text-[#44474e]">
                        <span>{ref.inDefinition ? '直白定义引用' : '例证/追问引用'}</span>
                        <ArrowUpRight className="w-3.5 h-3.5" />
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      </div>
    );
  }

  if (!card) return null;

  const patchCard = (patch: Partial<ConceptCard>) => {
    const latest = useCorpusStore.getState().concepts.find((c) => c.id === card.id) || card;
    const next: ConceptCard = { ...latest, ...patch };
    updateConcept(latest.id, next);
  };

  const runConceptFieldAssist = async <T,>(
    fieldKey: string,
    assistType: Parameters<typeof requestFieldAssist>[0],
    payload: Record<string, unknown>,
    buildPatch: (latestCard: ConceptCard, res: T) => Partial<ConceptCard> | null,
    fallbackErrMsg: string
  ) => {
    const targetCardId = card.id;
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
        .concepts.find((c) => c.id === targetCardId);
      if (!latestCard) return;
      const patch = buildPatch(latestCard, res);
      if (patch) {
        updateConcept(targetCardId, { ...latestCard, ...patch });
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

  const commitIdChange = () => {
    const clean = draftId.trim().replace(/[^a-zA-Z0-9_-]/g, '');
    if (!clean) {
      setIdCollisionError(null);
      setDraftId(card.id);
      return;
    }
    const collidingId = checkCardIdCollision({
      activeId: card.id,
      candidateId: clean,
      existingCards: concepts,
    });
    if (collidingId) {
      setIdCollisionError(
        `已存在 ID 为「${collidingId}」的概念卡片，请改用其他 ID，已恢复为「${card.id}」。`
      );
      setDraftId(card.id);
      return;
    }
    setIdCollisionError(null);
    if (clean !== card.id) {
      patchCard({ id: clean });
    }
  };

  const handleRawMarkdownChange = (nextMd: string) => {
    isLocalTextareaEditRef.current = true;
    setRawText(nextMd);
    let parsed: ConceptCard;
    try {
      parsed = parseConceptMarkdown(nextMd, card.id);
      setYamlParseError(null);
    } catch (err) {
      setYamlParseError(err instanceof Error ? err.message : 'YAML 头信息解析失败');
      return;
    }
    const { nextCard, collidingId } = resolveMarkdownCardIdEdit({
      activeId: card.id,
      parsed,
      existingCards: concepts,
    });
    if (collidingId) {
      setIdCollisionError(
        `已存在 ID 为「${collidingId}」的概念卡片，当前暂保留原 ID「${card.id}」，请继续输入或改用其他 ID。`
      );
    } else {
      setIdCollisionError(null);
    }
    updateConcept(card.id, nextCard);
  };

  const addExample = (kind: 'positive' | 'negative') => {
    const newEx: BoundaryExample = {
      id: `ex_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
      kind,
      content: '',
      reason: '',
    };
    patchCard({ examples: [...card.examples, newEx] });
  };

  const updateExample = (exId: string, patch: Partial<BoundaryExample>) => {
    patchCard({
      examples: card.examples.map((e) => (e.id === exId ? { ...e, ...patch } : e)),
    });
  };

  const removeExample = (exId: string) => {
    patchCard({ examples: card.examples.filter((e) => e.id !== exId) });
  };

  const addDialogueBranch = () => {
    const newBranch: DialogueBranch = {
      id: `br_${Date.now()}`,
      title: '新的边界追问',
      type: 'boundary_probe',
      turns: [
        { id: `t_u_${Date.now()}`, role: 'user', content: '' },
        { id: `t_a_${Date.now() + 1}`, role: 'assistant', content: '' },
      ],
    };
    patchCard({ dialogues: [...card.dialogues, newBranch] });
  };

  const updateBranch = (branchId: string, patch: Partial<DialogueBranch>) => {
    patchCard({
      dialogues: card.dialogues.map((b) => (b.id === branchId ? { ...b, ...patch } : b)),
    });
  };

  const removeBranch = (branchId: string) => {
    patchCard({ dialogues: card.dialogues.filter((b) => b.id !== branchId) });
  };

  const addTurnPair = (branchId: string) => {
    const branch = card.dialogues.find((b) => b.id === branchId);
    if (!branch) return;
    const now = Date.now();
    updateBranch(branchId, {
      turns: [
        ...branch.turns,
        { id: `t_u_${now}`, role: 'user', content: '' },
        { id: `t_a_${now + 1}`, role: 'assistant', content: '' },
      ],
    });
  };

  const updateTurn = (branchId: string, turnId: string, content: string) => {
    const branch = card.dialogues.find((b) => b.id === branchId);
    if (!branch) return;
    updateBranch(branchId, {
      turns: branch.turns.map((t) => (t.id === turnId ? { ...t, content } : t)),
    });
  };

  const removeTurn = (branchId: string, turnId: string) => {
    const branch = card.dialogues.find((b) => b.id === branchId);
    if (!branch) return;
    updateBranch(branchId, {
      turns: branch.turns.filter((t) => t.id !== turnId),
    });
  };

  const defLinks = extractBracketLinks(card.definition);
  const errors = cardIssues.filter((i) => i.severity === 'error');
  const warnings = cardIssues.filter((i) => i.severity === 'warning');
  const infos = cardIssues.filter((i) => i.severity === 'info');

  const diffLines =
    mode === 'diff'
      ? rustDiffLines ??
        computeLineDiff(baselineConcepts[card.id] || '', serializeConceptMarkdown(card))
      : [];

  return (
    <div className="h-full flex flex-col bg-white overflow-hidden">
      {/* Header */}
      <div className="px-4 py-3 border-b border-[#cbd5e1] shrink-0">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[11px] text-[#44474e] tabular-nums">
              <span className="text-[#1b365d] font-semibold">L{nodeInfo?.depth ?? 0}</span>
              <span aria-hidden="true">·</span>
              <span className={card.status === 'anchor' ? 'text-[#134e4a] font-semibold' : ''}>
                {card.status === 'anchor' ? '观测锚点' : '活跃概念'}
              </span>
              <span aria-hidden="true">·</span>
              <span>依赖 {nodeInfo?.dependencies.length ?? 0}</span>
              <span aria-hidden="true">·</span>
              <span>引用 {nodeInfo?.dependents.length ?? 0}</span>
              {cardDraftChange && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="text-[#1b365d] font-semibold">
                    {cardDraftChange.action === 'added' ? '新增草稿' : '已修改'}
                  </span>
                </>
              )}
            </div>
            <h2 className="mt-0.5 font-display text-lg font-bold text-[#111c2d] truncate">
              {card.title || '未命名概念'}
            </h2>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {cardDraftChange && (
              <button
                type="button"
                onClick={() => revertConceptDraft(card.id)}
                title="撤销本地草稿改动"
                className="inline-flex items-center gap-1 px-2 py-1 text-xs font-medium text-[#44474e] hover:text-[#111c2d] hover:bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                <span>撤销</span>
              </button>
            )}
            {onCloseMobile && (
              <button
                type="button"
                onClick={onCloseMobile}
                aria-label="关闭编辑面板"
                className="hidden lg:inline-flex p-1.5 text-[#44474e] hover:text-[#111c2d] rounded-[4px] hover:bg-[#f9f9ff]"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        {/* Mode Switcher — wraps cleanly at 350px */}
        <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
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
            {cardDraftChange && (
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
                <span className="sm:hidden">对比</span>
                <span className="hidden sm:inline">草稿对比</span>
              </button>
            )}
          </div>

          <span className="text-[11px] font-mono text-[#44474e] truncate max-w-full">
            concepts/{card.id}.md
          </span>
        </div>
      </div>

      {/* Live Local Quality Check Bar */}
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
        {errors.length === 0 && warnings.length === 0 && infos.length === 0 ? (
          <div className="flex items-center gap-2 text-xs text-[#134e4a]">
            <CheckCircle2 className="w-4 h-4 text-[#134e4a] shrink-0" />
            <span>本地实时质检通过：无循环依赖，结构与内容红线完整。</span>
          </div>
        ) : (
          <div className="space-y-1.5 max-h-32 overflow-y-auto pr-1">
            {errors.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-2 rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-2.5 py-1.5 text-xs text-[#be123c]"
              >
                <AlertCircle className="w-3.5 h-3.5 text-[#ba1a1a] shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="font-medium leading-snug">{issue.message}</p>
                  {issue.suggestion && (
                    <p className="mt-0.5 text-[#44474e] leading-snug">{issue.suggestion}</p>
                  )}
                </div>
              </div>
            ))}
            {warnings.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-2 rounded-[4px] border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-xs text-amber-950"
              >
                <AlertTriangle className="w-3.5 h-3.5 text-amber-700 shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="font-medium leading-snug">{issue.message}</p>
                  {issue.suggestion && (
                    <p className="mt-0.5 text-amber-900/80 leading-snug">{issue.suggestion}</p>
                  )}
                </div>
              </div>
            ))}
            {infos.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-2 rounded-[4px] border border-[#1b365d]/30 bg-[#eff6ff] px-2.5 py-1.5 text-xs text-[#002046]"
              >
                <Info className="w-3.5 h-3.5 text-[#1b365d] shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="font-medium leading-snug">{issue.message}</p>
                  {issue.suggestion && (
                    <p className="mt-0.5 text-[#44474e] leading-snug">{issue.suggestion}</p>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Body */}
      <div className="flex-1 overflow-y-auto p-4 sm:p-5">
        {mode === 'markdown' ? (
          <div className="h-full flex flex-col gap-2">
            <p className="text-xs text-[#44474e]">
              直接编辑标准 YAML Frontmatter + Markdown 文本，修改将实时同步回图谱与校验引擎。
            </p>
            <textarea
              value={rawText}
              onChange={(e) => handleRawMarkdownChange(e.target.value)}
              spellCheck={false}
              className="flex-1 min-h-[360px] w-full rounded-[4px] border border-[#cbd5e1] bg-[#111c2d] text-[#f9f9ff] font-mono text-xs leading-relaxed p-3.5 focus:outline-none focus:ring-2 focus:ring-[#1b365d]"
            />
          </div>
        ) : mode === 'diff' ? (
          <div className="space-y-3">
            <div className="flex items-center justify-between text-xs text-[#44474e]">
              <span>本地草稿与基线快照逐行对比</span>
              <button
                type="button"
                onClick={() => revertConceptDraft(card.id)}
                className="text-[#be123c] hover:underline font-medium"
              >
                放弃此卡片改动
              </button>
            </div>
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
          </div>
        ) : (
          <div className="space-y-5">
            {/* Basic Identity */}
            <section className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <div>
                <label className="block text-xs font-medium text-[#111c2d] mb-1">概念名称</label>
                <input
                  type="text"
                  value={card.title}
                  onChange={(e) => patchCard({ title: e.target.value })}
                  placeholder="例如：知识"
                  className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none focus:ring-2 focus:ring-[#eff6ff]"
                />
              </div>
              <div>
                <label className="block text-xs font-medium text-[#111c2d] mb-1">
                  文件 ID（英文/下划线）
                </label>
                <input
                  type="text"
                  value={draftId}
                  onChange={(e) => setDraftId(e.target.value.replace(/[^a-zA-Z0-9_-]/g, ''))}
                  onBlur={commitIdChange}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.currentTarget.blur();
                    }
                  }}
                  placeholder="例如：knowledge"
                  className={`w-full rounded-[4px] border px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:outline-none focus:ring-2 ${
                    idCollisionError
                      ? 'border-[#be123c] bg-[#fff1f2]/40 focus:border-[#be123c] focus:ring-[#fff1f2]'
                      : 'border-[#cbd5e1] focus:border-[#1b365d] focus:ring-[#eff6ff]'
                  }`}
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-[#111c2d] mb-1">节点类型</label>
                <div className="grid grid-cols-2 p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px]">
                  <button
                    type="button"
                    onClick={() => patchCard({ status: 'active' })}
                    className={`py-1 text-xs font-medium rounded-[4px] transition-colors ${
                      card.status === 'active'
                        ? 'bg-[#1b365d] text-white'
                        : 'text-[#44474e] hover:text-[#111c2d]'
                    }`}
                  >
                    活跃概念
                  </button>
                  <button
                    type="button"
                    onClick={() => patchCard({ status: 'anchor' })}
                    className={`py-1 text-xs font-medium rounded-[4px] transition-colors ${
                      card.status === 'anchor'
                        ? 'bg-[#134e4a] text-white'
                        : 'text-[#44474e] hover:text-[#111c2d]'
                    }`}
                  >
                    观测锚点
                  </button>
                </div>
              </div>

              <div>
                <label className="block text-xs font-medium text-[#111c2d] mb-1">
                  别名（逗号分隔）
                </label>
                <input
                  type="text"
                  value={card.aliases.join('，')}
                  onChange={(e) =>
                    patchCard({
                      aliases: e.target.value
                        .split(/[,，]/)
                        .map((s) => s.trim())
                        .filter(Boolean),
                    })
                  }
                  placeholder="可选，例如：认知主体, 人类个体"
                  className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none focus:ring-2 focus:ring-[#eff6ff]"
                />
              </div>
            </section>

            {/* Plain Definition */}
            <section className="pt-4 border-t border-[#e2e8f0]">
              <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                <label className="text-xs font-semibold text-[#111c2d]">
                  直白定义（必填 · 输入 <code className="font-mono text-[#1b365d]">[[</code> 补全依赖词）
                </label>
                <button
                  type="button"
                  disabled={aiBusyField !== null}
                  onClick={async () => {
                    const forbiddenIds = new Set<string>([card.id]);
                    const queue = [card.id];
                    while (queue.length > 0) {
                      const curr = queue.shift()!;
                      for (const parentId of dagReport.nodes[curr]?.dependents || []) {
                        if (!forbiddenIds.has(parentId)) {
                          forbiddenIds.add(parentId);
                          queue.push(parentId);
                        }
                      }
                    }
                    const forbiddenConcepts = Array.from(forbiddenIds)
                      .map((id) => dagReport.nodes[id]?.title)
                      .filter((t): t is string => Boolean(t));
                    const existingConcepts = concepts
                      .filter((c) => !forbiddenIds.has(c.id))
                      .map((c) => c.title);

                    await runConceptFieldAssist<{ text: string }>(
                      'definition',
                      'concept_definition',
                      {
                        title: card.title,
                        status: card.status,
                        definition: card.definition,
                        existingConcepts,
                        forbiddenConcepts,
                      },
                      (_latestCard, res) => (res.text ? { definition: res.text } : null),
                      'AI 生成定义失败'
                    );
                  }}
                  className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap shrink-0"
                >
                  {aiBusyField === 'definition' ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Wand2 className="w-3.5 h-3.5" />
                  )}
                  <span>
                    {aiBusyField === 'definition'
                      ? '生成中...'
                      : card.definition.trim()
                        ? 'AI 润色定义'
                        : 'AI 生成定义'}
                  </span>
                </button>
              </div>
              {aiError?.field === 'definition' && (
                <p className="mb-1.5 text-xs text-[#be123c]">{aiError.message}</p>
              )}
              <BracketAutocompleteTextarea
                value={card.definition}
                onChange={(definition) => patchCard({ definition })}
                excludeConceptId={card.id}
                rows={3}
                placeholder="例如：[[人]] 对 [[环境]] 的一套可以 [[稳定]] [[利用]] 的 [[经验]] 总结。"
              />
              {defLinks.length > 0 && (
                <div className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
                  <span className="text-[#44474e]">当前依赖：</span>
                  {defLinks.map((term) => {
                    const resolvedId = dagReport.termToNodeId[term];
                    const targetId = resolvedId || `redlink:${term}`;
                    const isUndefined = !resolvedId;
                    return (
                      <button
                        key={term}
                        type="button"
                        onClick={() => selectNode(targetId)}
                        className={`inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-[4px] font-mono text-[11px] hover:underline ${
                          isUndefined
                            ? 'bg-[#fff1f2] text-[#be123c] border border-dashed border-[#be123c]'
                            : 'bg-[#eff6ff] text-[#1b365d] border border-[#1b365d]/20'
                        }`}
                      >
                        <span>[[{term}]]</span>
                        {isUndefined && <span>(红链)</span>}
                      </button>
                    );
                  })}
                </div>
              )}
            </section>

            {/* Observation Anchor Criterion */}
            <section className="pt-4 border-t border-[#e2e8f0]">
              <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                <label className="text-xs font-semibold text-[#111c2d]">
                  观测判据
                  {card.status === 'anchor' && (
                    <span className="ml-1.5 text-[#be123c] font-normal">（观测锚点必填）</span>
                  )}
                </label>
                <button
                  type="button"
                  disabled={aiBusyField !== null}
                  onClick={async () => {
                    await runConceptFieldAssist<{ text: string }>(
                      'anchor',
                      'concept_anchor',
                      {
                        title: card.title,
                        definition: card.definition,
                        anchorCriterion: card.anchorCriterion,
                      },
                      (_latestCard, res) => (res.text ? { anchorCriterion: res.text } : null),
                      'AI 生成观测判据失败'
                    );
                  }}
                  className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap shrink-0"
                >
                  {aiBusyField === 'anchor' ? (
                    <Loader2 className="w-3.5 h-3.5 animate-spin" />
                  ) : (
                    <Wand2 className="w-3.5 h-3.5" />
                  )}
                  <span>{aiBusyField === 'anchor' ? '生成中...' : 'AI 生成观测判据'}</span>
                </button>
              </div>
              {aiError?.field === 'anchor' && (
                <p className="mb-1.5 text-xs text-[#be123c]">{aiError.message}</p>
              )}
              <BracketAutocompleteTextarea
                value={card.anchorCriterion}
                onChange={(anchorCriterion) => patchCard({ anchorCriterion })}
                excludeConceptId={card.id}
                rows={2}
                placeholder={
                  card.status === 'anchor'
                    ? '请描述任何人都能复现的具体观测动作与二元判定标准...'
                    : '活跃概念可留空，或补充辅助验证方法'
                }
              />
            </section>

            {/* Boundary & Counterexamples */}
            <section className="pt-4 border-t border-[#e2e8f0] space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-xs font-semibold text-[#111c2d]">边界与反例（必填）</h3>
                  <p className="text-[11px] text-[#44474e] mt-0.5">
                    明确划定什么情况不属于该概念，避免定义泛化。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    disabled={aiBusyField !== null}
                    onClick={async () => {
                      await runConceptFieldAssist<{
                        examples: Array<{
                          kind: 'positive' | 'negative';
                          content: string;
                          reason: string;
                        }>;
                      }>(
                        'examples',
                        'concept_examples',
                        {
                          title: card.title,
                          definition: card.definition,
                          existingExamples: card.examples
                            .filter((e) => e.content.trim())
                            .map((e) => `[${e.kind === 'positive' ? '正例' : '反例'}] ${e.content}`),
                        },
                        (latestCard, res) => {
                          if (!res.examples?.length) return null;
                          const existingNonEmpty = latestCard.examples.filter(
                            (e) => e.content.trim() || e.reason.trim()
                          );
                          const generated: BoundaryExample[] = res.examples.map((ex, i) => ({
                            id: `ex_ai_${Date.now()}_${i}`,
                            kind: ex.kind,
                            content: ex.content,
                            reason: ex.reason,
                          }));
                          return { examples: [...existingNonEmpty, ...generated] };
                        },
                        'AI 补充正反例失败'
                      );
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    {aiBusyField === 'examples' ? (
                      <Loader2 className="w-3 h-3 animate-spin" />
                    ) : (
                      <Wand2 className="w-3 h-3" />
                    )}
                    <span>{aiBusyField === 'examples' ? '生成中...' : 'AI 补充正反例'}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => addExample('negative')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    <Plus className="w-3 h-3" />
                    <span>反例</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => addExample('positive')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    <Plus className="w-3 h-3" />
                    <span>正例</span>
                  </button>
                </div>
              </div>
              {aiError?.field === 'examples' && (
                <p className="text-xs text-[#be123c]">{aiError.message}</p>
              )}

              {card.examples.length === 0 ? (
                <p className="text-xs text-[#44474e] py-3 text-center border border-dashed border-[#cbd5e1] rounded-[4px]">
                  尚未添加正反例边界，请点击上方按钮补充至少 1 条反例。
                </p>
              ) : (
                <div className="space-y-2.5">
                  {card.examples.map((ex, idx) => (
                    <div
                      key={ex.id}
                      className="rounded-[4px] border border-[#cbd5e1] p-3 space-y-2 bg-[#f9f9ff]"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="inline-flex items-center p-0.5 bg-white border border-[#cbd5e1] rounded-[4px]">
                          <button
                            type="button"
                            onClick={() => updateExample(ex.id, { kind: 'negative' })}
                            className={`px-2 py-0.5 text-[11px] font-medium rounded-[4px] ${
                              ex.kind === 'negative'
                                ? 'bg-[#fff1f2] text-[#be123c] font-semibold'
                                : 'text-[#44474e]'
                            }`}
                          >
                            反例 #{idx + 1}
                          </button>
                          <button
                            type="button"
                            onClick={() => updateExample(ex.id, { kind: 'positive' })}
                            className={`px-2 py-0.5 text-[11px] font-medium rounded-[4px] ${
                              ex.kind === 'positive'
                                ? 'bg-[#f0fdf4] text-[#134e4a] font-semibold'
                                : 'text-[#44474e]'
                            }`}
                          >
                            正例 #{idx + 1}
                          </button>
                        </div>
                        <button
                          type="button"
                          onClick={() => removeExample(ex.id)}
                          aria-label="删除例证"
                          className="p-1 text-[#44474e] hover:text-[#be123c] rounded-[4px]"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                      <input
                        type="text"
                        value={ex.content}
                        onChange={(e) => updateExample(ex.id, { content: e.target.value })}
                        placeholder="描述具体案例情景..."
                        className="w-full rounded-[4px] border border-[#cbd5e1] bg-white px-2.5 py-1.5 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                      <BracketAutocompleteTextarea
                        value={ex.reason}
                        onChange={(reason) => updateExample(ex.id, { reason })}
                        excludeConceptId={card.id}
                        rows={1}
                        placeholder="判定原因（可用 [[词条]] 指明违背或满足哪一项条件）"
                      />
                    </div>
                  ))}
                </div>
              )}
            </section>

            {/* Free Follow-up Multi-turn Dialogues */}
            <section className="pt-4 border-t border-[#e2e8f0] space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-xs font-semibold text-[#111c2d]">
                    自由追问与推演（{card.dialogues.length} 个分支）
                  </h3>
                  <p className="text-[11px] text-[#44474e] mt-0.5">
                    用于生成高质量多轮长对话训练数据，支持 4 类推演模式。
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    disabled={aiBusyField !== null}
                    onClick={async () => {
                      await runConceptFieldAssist<{
                        title: string;
                        type: DialogueType;
                        turns: Array<{ role: 'user' | 'assistant'; content: string }>;
                      }>(
                        'dialogue_new',
                        'concept_dialogue_branch',
                        {
                          title: card.title,
                          definition: card.definition,
                          dialogueType: 'boundary_probe',
                        },
                        (latestCard, res) => {
                          if (!res.turns?.length) return null;
                          const newBranch: DialogueBranch = {
                            id: `br_ai_${Date.now()}`,
                            title: res.title || 'AI 边界追问',
                            type: res.type || 'boundary_probe',
                            turns: res.turns.map((t, i) => ({
                              id: `t_ai_${Date.now()}_${i}`,
                              role: t.role,
                              content: t.content,
                            })),
                          };
                          return { dialogues: [...latestCard.dialogues, newBranch] };
                        },
                        'AI 生成追问分支失败'
                      );
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    {aiBusyField === 'dialogue_new' ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Wand2 className="w-3.5 h-3.5" />
                    )}
                    <span>{aiBusyField === 'dialogue_new' ? '生成中...' : 'AI 生成追问'}</span>
                  </button>
                  <button
                    type="button"
                    onClick={addDialogueBranch}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
                  >
                    <MessageSquarePlus className="w-3.5 h-3.5" />
                    <span>手动新增</span>
                  </button>
                </div>
              </div>
              {aiError?.field === 'dialogue_new' && (
                <p className="text-xs text-[#be123c]">{aiError.message}</p>
              )}

              {card.dialogues.map((branch, bIdx) => (
                <div
                  key={branch.id}
                  className="rounded-[4px] border border-[#cbd5e1] p-3.5 space-y-3 bg-white"
                >
                  <div className="flex flex-col sm:flex-row sm:items-center gap-2">
                    <input
                      type="text"
                      value={branch.title}
                      onChange={(e) => updateBranch(branch.id, { title: e.target.value })}
                      placeholder={`分支 ${bIdx + 1} 标题`}
                      className="flex-1 rounded-[4px] border border-[#cbd5e1] px-2.5 py-1.5 text-xs font-medium text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                    />
                    <div className="flex items-center gap-1.5">
                      <select
                        value={branch.type}
                        onChange={(e) =>
                          updateBranch(branch.id, { type: e.target.value as DialogueType })
                        }
                        className="rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] px-2 py-1.5 text-xs text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      >
                        {(Object.keys(DIALOGUE_TYPE_LABELS) as DialogueType[]).map((t) => (
                          <option key={t} value={t}>
                            {DIALOGUE_TYPE_LABELS[t]}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={() => removeBranch(branch.id)}
                        aria-label="删除对话分支"
                        className="p-1.5 text-[#44474e] hover:text-[#be123c] rounded-[4px]"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                  <p className="text-[11px] text-[#44474e]">
                    {DIALOGUE_TYPE_DESCRIPTIONS[branch.type]}
                  </p>

                  <div className="space-y-2.5">
                    {branch.turns.map((turn) => (
                      <div key={turn.id} className="space-y-1">
                        <div className="flex items-center justify-between text-[11px]">
                          <span
                            className={`font-semibold ${
                              turn.role === 'user' ? 'text-[#111c2d]' : 'text-[#1b365d]'
                            }`}
                          >
                            {turn.role === 'user' ? '追问者 (U)' : '严谨回答 (A)'}
                          </span>
                          <button
                            type="button"
                            onClick={() => removeTurn(branch.id, turn.id)}
                            className="text-[#44474e] hover:text-[#be123c]"
                          >
                            移除
                          </button>
                        </div>
                        <BracketAutocompleteTextarea
                          value={turn.content}
                          onChange={(val) => updateTurn(branch.id, turn.id, val)}
                          excludeConceptId={card.id}
                          rows={turn.role === 'user' ? 2 : 3}
                          placeholder={
                            turn.role === 'user'
                              ? '提出犀利追问、边界反例或近义辨析...'
                              : '严格依据定义与依赖概念作答，避免比喻...'
                          }
                          className={turn.role === 'assistant' ? 'bg-[#f9f9ff]' : ''}
                        />
                      </div>
                    ))}
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => addTurnPair(branch.id)}
                      className="inline-flex items-center gap-1 text-xs font-medium text-[#1b365d] hover:underline"
                    >
                      <Plus className="w-3.5 h-3.5" />
                      <span>追加一轮问答 (U + A)</span>
                    </button>

                    <button
                      type="button"
                      disabled={aiBusyField !== null}
                      onClick={async () => {
                        const lastUser = [...branch.turns]
                          .reverse()
                          .find((t) => t.role === 'user' && t.content.trim());
                        if (!lastUser) {
                          setAiError({
                            field: `branch_${branch.id}`,
                            message: '请先在追问者 (U) 输入框填写问题，再让 AI 补全回答。',
                          });
                          return;
                        }
                        const targetBranchId = branch.id;
                        const historyText = branch.turns
                          .filter((t) => t.id !== lastUser.id && t.content.trim())
                          .map((t) => `${t.role === 'user' ? 'U' : 'A'}: ${t.content}`)
                          .join('\n');
                        await runConceptFieldAssist<{ text: string }>(
                          `branch_${targetBranchId}`,
                          'concept_dialogue_reply',
                          {
                            title: card.title,
                            definition: card.definition,
                            question: lastUser.content,
                            historyText,
                          },
                          (latestCard, res) => {
                            if (!res.text) return null;
                            const latestBranch = latestCard.dialogues.find(
                              (b) => b.id === targetBranchId
                            );
                            if (!latestBranch) return null;
                            const lastTurn = latestBranch.turns[latestBranch.turns.length - 1];
                            const nextTurns =
                              lastTurn &&
                              lastTurn.role === 'assistant' &&
                              !lastTurn.content.trim()
                                ? latestBranch.turns.map((t) =>
                                    t.id === lastTurn.id ? { ...t, content: res.text } : t
                                  )
                                : [
                                    ...latestBranch.turns,
                                    {
                                      id: `t_ai_${Date.now()}`,
                                      role: 'assistant' as const,
                                      content: res.text,
                                    },
                                  ];
                            return {
                              dialogues: latestCard.dialogues.map((b) =>
                                b.id === targetBranchId ? { ...b, turns: nextTurns } : b
                              ),
                            };
                          },
                          'AI 生成回答失败'
                        );
                      }}
                      className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#1b365d] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white disabled:opacity-50 border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
                    >
                      {aiBusyField === `branch_${branch.id}` ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <Wand2 className="w-3 h-3" />
                      )}
                      <span>
                        {aiBusyField === `branch_${branch.id}` ? '回答中...' : 'AI 补全严谨回答'}
                      </span>
                    </button>
                  </div>
                  {aiError?.field === `branch_${branch.id}` && (
                    <p className="text-xs text-[#be123c]">{aiError.message}</p>
                  )}
                </div>
              ))}
            </section>

            {/* Danger zone */}
            <section className="pt-4 border-t border-[#e2e8f0] flex items-center justify-between gap-2">
              <span className="text-xs text-[#44474e]">本地编辑自动保存至沙盒草稿</span>
              {!confirmDelete ? (
                <button
                  type="button"
                  onClick={() => setConfirmDelete(true)}
                  className="inline-flex items-center gap-1 text-xs font-medium text-[#44474e] hover:text-[#be123c] transition-colors whitespace-nowrap"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>删除此概念</span>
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
                    onClick={() => deleteConcept(card.id)}
                    className="px-2.5 py-1 text-xs font-medium text-white bg-[#be123c] hover:bg-[#ba1a1a] rounded-[4px]"
                  >
                    确认删除
                  </button>
                </div>
              )}
            </section>
          </div>
        )}
      </div>
    </div>
  );
}
