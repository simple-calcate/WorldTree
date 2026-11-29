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
import { useEffect, useMemo, useState } from 'react';
import { requestFieldAssist } from '../../api/aiFieldAssist';
import { getRedLinkTerm, isRedLinkNodeId } from '../../engine/dagEngine';
import { computeLineDiff } from '../../engine/diff';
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

  const selectNode = useCorpusStore((s) => s.selectNode);
  const updateConcept = useCorpusStore((s) => s.updateConcept);
  const claimRedLink = useCorpusStore((s) => s.claimRedLink);
  const deleteConcept = useCorpusStore((s) => s.deleteConcept);
  const revertConceptDraft = useCorpusStore((s) => s.revertConceptDraft);
  const createConcept = useCorpusStore((s) => s.createConcept);

  const [mode, setMode] = useState<EditorMode>('form');
  const [rawText, setRawText] = useState('');
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [aiBusyField, setAiBusyField] = useState<string | null>(null);
  const [aiError, setAiError] = useState<{ field: string; message: string } | null>(null);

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

  const nodeInfo = selectedNodeId ? dagReport.nodes[selectedNodeId] : undefined;
  const cardIssues = card ? validationReport.byCardId[card.id] || [] : [];
  const cardDraftChange = card
    ? draftChanges.find((d) => d.cardType === 'concept' && d.cardId === card.id)
    : undefined;

  useEffect(() => {
    if (card) {
      setRawText(serializeConceptMarkdown(card));
      setConfirmDelete(false);
      setAiError(null);
    }
  }, [card?.id]);

  // Keep markdown textarea synchronized when switching into markdown mode
  const handleSwitchMode = (nextMode: EditorMode) => {
    if (card && nextMode === 'markdown') {
      setRawText(serializeConceptMarkdown(card));
    }
    setMode(nextMode);
  };

  if (!selectedNodeId) {
    return (
      <div className="h-full flex flex-col items-center justify-center p-8 text-center bg-white">
        <p className="text-sm font-medium text-slate-900">未选中任何概念节点</p>
        <p className="mt-1.5 text-xs text-slate-500 max-w-xs leading-relaxed">
          点击左侧图谱中的任意节点查看或实时编辑定义；也可以直接创建新的概念卡片。
        </p>
        <button
          type="button"
          onClick={() => createConcept('新概念')}
          className="mt-4 inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-lg transition-colors"
        >
          <Plus className="w-3.5 h-3.5" />
          <span>新建概念卡片</span>
        </button>
      </div>
    );
  }

  // Red Link inspection & 1-click claim panel
  if (isRedLink) {
    return (
      <div className="h-full flex flex-col bg-white overflow-hidden">
        <div className="px-5 py-4 border-b border-slate-200 flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-2 text-xs text-red-700">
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
            <h2 className="mt-1 font-display text-lg font-bold text-slate-950 truncate">
              {redLinkTerm}
            </h2>
          </div>
          {onCloseMobile && (
            <button
              type="button"
              onClick={onCloseMobile}
              aria-label="关闭面板"
              className="p-2 text-slate-500 hover:text-slate-900 rounded-lg hover:bg-slate-100"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        <div className="flex-1 overflow-y-auto p-5 space-y-6">
          <div className="rounded-lg border border-red-200 bg-red-50/70 p-4">
            <p className="text-sm font-medium text-red-950">该词条尚未创建概念卡片</p>
            <p className="mt-1.5 text-xs text-red-900/80 leading-relaxed">
              其他卡片使用 <code className="font-mono">[[{redLinkTerm}]]</code> 引用了该词条。在它被定义之前，图谱将其作为临时叶子节点（L0）展示。认领后即可为它补全直白定义、观测判据或向下拆解依赖。
            </p>
            <button
              type="button"
              onClick={() => claimRedLink(redLinkTerm)}
              className="mt-4 w-full sm:w-auto inline-flex items-center justify-center gap-2 px-4 py-2.5 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-lg transition-colors"
            >
              <Plus className="w-4 h-4" />
              <span>认领并创建「{redLinkTerm}」卡片</span>
            </button>
          </div>

          {redLinkEntry && redLinkEntry.citedByConcepts.length > 0 && (
            <div>
              <h3 className="text-xs font-semibold text-slate-500 mb-2.5">
                引用该词条的概念卡片（{redLinkEntry.citedByConcepts.length}）
              </h3>
              <ul className="divide-y divide-slate-100 border border-slate-200 rounded-lg overflow-hidden">
                {redLinkEntry.citedByConcepts.map((ref) => (
                  <li key={ref.id}>
                    <button
                      type="button"
                      onClick={() => selectNode(ref.id)}
                      className="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left hover:bg-slate-50 transition-colors"
                    >
                      <span className="text-sm font-medium text-slate-900">{ref.title}</span>
                      <span className="inline-flex items-center gap-1 text-xs text-slate-500">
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
    const next: ConceptCard = { ...card, ...patch };
    updateConcept(card.id, next);
  };

  const handleRawMarkdownChange = (nextMd: string) => {
    setRawText(nextMd);
    const parsed = parseConceptMarkdown(nextMd, card.id);
    // Keep stable ID if user accidentally cleared frontmatter id while typing
    if (!parsed.id.trim()) parsed.id = card.id;
    updateConcept(card.id, parsed);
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
      ? computeLineDiff(baselineConcepts[card.id] || '', serializeConceptMarkdown(card))
      : [];

  return (
    <div className="h-full flex flex-col bg-white overflow-hidden">
      {/* Header */}
      <div className="px-5 py-3.5 border-b border-slate-200 shrink-0">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-slate-500 tabular-nums">
              <span className="font-mono text-slate-700">L{nodeInfo?.depth ?? 0}</span>
              <span aria-hidden="true">·</span>
              <span className={card.status === 'anchor' ? 'text-emerald-700 font-medium' : ''}>
                {card.status === 'anchor' ? '观测锚点' : '活跃概念'}
              </span>
              <span aria-hidden="true">·</span>
              <span>依赖 {nodeInfo?.dependencies.length ?? 0}</span>
              <span aria-hidden="true">·</span>
              <span>被引用 {nodeInfo?.dependents.length ?? 0}</span>
              {cardDraftChange && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="text-amber-700 font-medium">
                    {cardDraftChange.action === 'added' ? '本地新增草稿' : '本地已修改'}
                  </span>
                </>
              )}
            </div>
            <h2 className="mt-0.5 font-display text-lg font-bold text-slate-950 truncate">
              {card.title || '未命名概念'}
            </h2>
          </div>

          <div className="flex items-center gap-1 shrink-0">
            {cardDraftChange && (
              <button
                type="button"
                onClick={() => revertConceptDraft(card.id)}
                title="撤销本地草稿改动"
                className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:text-slate-900 hover:bg-slate-100 rounded-md transition-colors whitespace-nowrap"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                <span className="hidden sm:inline">撤销</span>
              </button>
            )}
            {onCloseMobile && (
              <button
                type="button"
                onClick={onCloseMobile}
                aria-label="关闭编辑面板"
                className="p-2 text-slate-500 hover:text-slate-900 rounded-lg hover:bg-slate-100"
              >
                <X className="w-4 h-4" />
              </button>
            )}
          </div>
        </div>

        {/* Mode Switcher */}
        <div className="mt-3 flex items-center justify-between gap-2">
          <div className="inline-flex items-center p-0.5 bg-slate-100 rounded-lg">
            <button
              type="button"
              onClick={() => handleSwitchMode('form')}
              className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                mode === 'form'
                  ? 'bg-white text-slate-950 shadow-xs'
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
                  ? 'bg-white text-slate-950 shadow-xs'
                  : 'text-slate-600 hover:text-slate-900'
              }`}
            >
              <Code2 className="w-3.5 h-3.5" />
              <span>Markdown 源码</span>
            </button>
            {cardDraftChange && (
              <button
                type="button"
                onClick={() => handleSwitchMode('diff')}
                className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                  mode === 'diff'
                    ? 'bg-white text-slate-950 shadow-xs'
                    : 'text-slate-600 hover:text-slate-900'
                }`}
              >
                <FileDiff className="w-3.5 h-3.5" />
                <span>草稿对比</span>
              </button>
            )}
          </div>

          <span className="text-[11px] font-mono text-slate-400 truncate">
            concepts/{card.id}.md
          </span>
        </div>
      </div>

      {/* Live Local Quality Check Bar */}
      <div className="px-5 py-2.5 border-b border-slate-200 bg-slate-50/70 shrink-0 space-y-2">
        {errors.length === 0 && warnings.length === 0 && infos.length === 0 ? (
          <div className="flex items-center gap-2 text-xs text-emerald-800">
            <CheckCircle2 className="w-4 h-4 text-emerald-600 shrink-0" />
            <span>本地实时质检通过：无循环依赖，结构与内容红线完整。</span>
          </div>
        ) : (
          <div className="space-y-1.5 max-h-36 overflow-y-auto pr-1">
            {errors.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-2 rounded-md border border-red-200 bg-red-50 px-2.5 py-2 text-xs text-red-900"
              >
                <AlertCircle className="w-3.5 h-3.5 text-red-600 shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="font-medium leading-snug">{issue.message}</p>
                  {issue.suggestion && (
                    <p className="mt-0.5 text-red-800/80 leading-snug">{issue.suggestion}</p>
                  )}
                </div>
              </div>
            ))}
            {warnings.map((issue) => (
              <div
                key={issue.id}
                className="flex items-start gap-2 rounded-md border border-amber-200 bg-amber-50 px-2.5 py-2 text-xs text-amber-950"
              >
                <AlertTriangle className="w-3.5 h-3.5 text-amber-600 shrink-0 mt-0.5" />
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
                className="flex items-start gap-2 rounded-md border border-blue-200 bg-blue-50/70 px-2.5 py-2 text-xs text-blue-950"
              >
                <Info className="w-3.5 h-3.5 text-blue-600 shrink-0 mt-0.5" />
                <div className="min-w-0">
                  <p className="font-medium leading-snug">{issue.message}</p>
                  {issue.suggestion && (
                    <p className="mt-0.5 text-blue-900/80 leading-snug">{issue.suggestion}</p>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Body */}
      <div className="flex-1 overflow-y-auto p-5">
        {mode === 'markdown' ? (
          <div className="h-full flex flex-col gap-2">
            <p className="text-xs text-slate-500">
              直接编辑标准 YAML Frontmatter + Markdown 文本，修改将实时同步回图谱与校验引擎。
            </p>
            <textarea
              value={rawText}
              onChange={(e) => handleRawMarkdownChange(e.target.value)}
              spellCheck={false}
              className="flex-1 min-h-[420px] w-full rounded-lg border border-slate-200 bg-slate-950 text-slate-100 font-mono text-xs leading-relaxed p-4 focus:outline-none focus:ring-2 focus:ring-blue-600"
            />
          </div>
        ) : mode === 'diff' ? (
          <div className="space-y-3">
            <div className="flex items-center justify-between text-xs text-slate-500">
              <span>本地草稿与基线快照逐行对比</span>
              <button
                type="button"
                onClick={() => revertConceptDraft(card.id)}
                className="text-red-700 hover:underline font-medium"
              >
                放弃此卡片改动
              </button>
            </div>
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
          </div>
        ) : (
          <div className="space-y-6">
            {/* Basic Identity */}
            <section className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
              <div>
                <label className="block text-xs font-medium text-slate-700 mb-1">概念名称</label>
                <input
                  type="text"
                  value={card.title}
                  onChange={(e) => patchCard({ title: e.target.value })}
                  placeholder="例如：知识"
                  className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100"
                />
              </div>
              <div>
                <label className="block text-xs font-medium text-slate-700 mb-1">
                  文件 ID（英文/下划线）
                </label>
                <input
                  type="text"
                  value={card.id}
                  onChange={(e) =>
                    patchCard({ id: e.target.value.replace(/[^a-zA-Z0-9_-]/g, '') })
                  }
                  placeholder="例如：knowledge"
                  className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100"
                />
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-700 mb-1">节点类型</label>
                <div className="grid grid-cols-2 p-0.5 bg-slate-100 rounded-lg">
                  <button
                    type="button"
                    onClick={() => patchCard({ status: 'active' })}
                    className={`py-1.5 text-xs font-medium rounded-md transition-colors ${
                      card.status === 'active'
                        ? 'bg-white text-slate-950 shadow-xs'
                        : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    活跃概念
                  </button>
                  <button
                    type="button"
                    onClick={() => patchCard({ status: 'anchor' })}
                    className={`py-1.5 text-xs font-medium rounded-md transition-colors ${
                      card.status === 'anchor'
                        ? 'bg-white text-emerald-800 shadow-xs'
                        : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    观测锚点
                  </button>
                </div>
              </div>

              <div>
                <label className="block text-xs font-medium text-slate-700 mb-1">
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
                  className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100"
                />
              </div>
            </section>

            {/* Plain Definition */}
            <section className="pt-4 border-t border-slate-100">
              <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                <label className="text-xs font-semibold text-slate-800">
                  直白定义（必填 · 输入 <code className="font-mono text-blue-700">[[</code> 补全依赖词）
                </label>
                <button
                  type="button"
                  disabled={aiBusyField !== null}
                  onClick={async () => {
                    setAiBusyField('definition');
                    setAiError(null);
                    try {
                      // Collect upstream dependents so AI strictly avoids introducing cycles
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

                      const res = await requestFieldAssist<{ text: string }>(
                        'concept_definition',
                        {
                          title: card.title,
                          status: card.status,
                          definition: card.definition,
                          existingConcepts,
                          forbiddenConcepts,
                        }
                      );
                      if (res.text) patchCard({ definition: res.text });
                    } catch (err) {
                      setAiError({
                        field: 'definition',
                        message: err instanceof Error ? err.message : 'AI 生成定义失败',
                      });
                    } finally {
                      setAiBusyField(null);
                    }
                  }}
                  className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 disabled:opacity-50 border border-blue-200 rounded-md transition-colors whitespace-nowrap shrink-0"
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
                <p className="mb-1.5 text-xs text-red-700">{aiError.message}</p>
              )}
              <BracketAutocompleteTextarea
                value={card.definition}
                onChange={(definition) => patchCard({ definition })}
                excludeConceptId={card.id}
                rows={3}
                placeholder="例如：[[人]] 对 [[环境]] 的一套可以 [[稳定]] [[利用]] 的 [[经验]] 总结。"
              />
              {defLinks.length > 0 && (
                <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
                  <span className="text-slate-500">当前依赖：</span>
                  {defLinks.map((term) => {
                    const resolvedId = dagReport.termToNodeId[term];
                    const targetId = resolvedId || `redlink:${term}`;
                    const isUndefined = !resolvedId;
                    return (
                      <button
                        key={term}
                        type="button"
                        onClick={() => selectNode(targetId)}
                        className={`inline-flex items-center gap-0.5 hover:underline ${
                          isUndefined ? 'text-red-700 font-medium' : 'text-blue-700 font-medium'
                        }`}
                      >
                        <span>{term}</span>
                        {isUndefined && <span className="text-[11px]">(红链)</span>}
                      </button>
                    );
                  })}
                </div>
              )}
            </section>

            {/* Observation Anchor Criterion */}
            <section className="pt-4 border-t border-slate-100">
              <div className="flex flex-wrap items-center justify-between gap-2 mb-1.5">
                <label className="text-xs font-semibold text-slate-800">
                  观测判据
                  {card.status === 'anchor' && (
                    <span className="ml-1.5 text-red-600 font-normal">（观测锚点必填）</span>
                  )}
                </label>
                <button
                  type="button"
                  disabled={aiBusyField !== null}
                  onClick={async () => {
                    setAiBusyField('anchor');
                    setAiError(null);
                    try {
                      const res = await requestFieldAssist<{ text: string }>('concept_anchor', {
                        title: card.title,
                        definition: card.definition,
                        anchorCriterion: card.anchorCriterion,
                      });
                      if (res.text) patchCard({ anchorCriterion: res.text });
                    } catch (err) {
                      setAiError({
                        field: 'anchor',
                        message: err instanceof Error ? err.message : 'AI 生成观测判据失败',
                      });
                    } finally {
                      setAiBusyField(null);
                    }
                  }}
                  className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 disabled:opacity-50 border border-blue-200 rounded-md transition-colors whitespace-nowrap shrink-0"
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
                <p className="mb-1.5 text-xs text-red-700">{aiError.message}</p>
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
            <section className="pt-4 border-t border-slate-100 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-xs font-semibold text-slate-800">边界与反例（必填）</h3>
                  <p className="text-[11px] text-slate-500 mt-0.5">
                    明确划定什么情况不属于该概念，避免定义泛化。
                  </p>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    disabled={aiBusyField !== null}
                    onClick={async () => {
                      setAiBusyField('examples');
                      setAiError(null);
                      try {
                        const res = await requestFieldAssist<{
                          examples: Array<{
                            kind: 'positive' | 'negative';
                            content: string;
                            reason: string;
                          }>;
                        }>('concept_examples', {
                          title: card.title,
                          definition: card.definition,
                          existingExamples: card.examples
                            .filter((e) => e.content.trim())
                            .map((e) => `[${e.kind === 'positive' ? '正例' : '反例'}] ${e.content}`),
                        });
                        if (res.examples?.length) {
                          const existingNonEmpty = card.examples.filter(
                            (e) => e.content.trim() || e.reason.trim()
                          );
                          const generated: BoundaryExample[] = res.examples.map((ex, i) => ({
                            id: `ex_ai_${Date.now()}_${i}`,
                            kind: ex.kind,
                            content: ex.content,
                            reason: ex.reason,
                          }));
                          patchCard({ examples: [...existingNonEmpty, ...generated] });
                        }
                      } catch (err) {
                        setAiError({
                          field: 'examples',
                          message: err instanceof Error ? err.message : 'AI 补充正反例失败',
                        });
                      } finally {
                        setAiBusyField(null);
                      }
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 disabled:opacity-50 border border-blue-200 rounded-md transition-colors whitespace-nowrap"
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
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 hover:bg-slate-50 rounded-md transition-colors whitespace-nowrap"
                  >
                    <Plus className="w-3 h-3" />
                    <span>反例</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => addExample('positive')}
                    className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 hover:bg-slate-50 rounded-md transition-colors whitespace-nowrap"
                  >
                    <Plus className="w-3 h-3" />
                    <span>正例</span>
                  </button>
                </div>
              </div>
              {aiError?.field === 'examples' && (
                <p className="text-xs text-red-700">{aiError.message}</p>
              )}

              {card.examples.length === 0 ? (
                <p className="text-xs text-slate-500 py-3 text-center border border-dashed border-slate-200 rounded-lg">
                  尚未添加正反例边界，请点击上方按钮补充至少 1 条反例。
                </p>
              ) : (
                <div className="space-y-3">
                  {card.examples.map((ex, idx) => (
                    <div
                      key={ex.id}
                      className="rounded-lg border border-slate-200 p-3 space-y-2 bg-slate-50/40"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="inline-flex items-center p-0.5 bg-slate-100 rounded-md">
                          <button
                            type="button"
                            onClick={() => updateExample(ex.id, { kind: 'negative' })}
                            className={`px-2 py-0.5 text-[11px] font-medium rounded ${
                              ex.kind === 'negative'
                                ? 'bg-white text-red-700 shadow-2xs'
                                : 'text-slate-500'
                            }`}
                          >
                            反例 #{idx + 1}
                          </button>
                          <button
                            type="button"
                            onClick={() => updateExample(ex.id, { kind: 'positive' })}
                            className={`px-2 py-0.5 text-[11px] font-medium rounded ${
                              ex.kind === 'positive'
                                ? 'bg-white text-emerald-700 shadow-2xs'
                                : 'text-slate-500'
                            }`}
                          >
                            正例 #{idx + 1}
                          </button>
                        </div>
                        <button
                          type="button"
                          onClick={() => removeExample(ex.id)}
                          aria-label="删除例证"
                          className="p-1 text-slate-400 hover:text-red-600 rounded"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      </div>
                      <input
                        type="text"
                        value={ex.content}
                        onChange={(e) => updateExample(ex.id, { content: e.target.value })}
                        placeholder="描述具体案例情景..."
                        className="w-full rounded-md border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-900 focus:border-blue-600 focus:outline-none"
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
            <section className="pt-4 border-t border-slate-100 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-xs font-semibold text-slate-800">
                    自由追问与推演（{card.dialogues.length} 个分支）
                  </h3>
                  <p className="text-[11px] text-slate-500 mt-0.5">
                    用于生成高质量多轮长对话训练数据，支持 4 类推演模式。
                  </p>
                </div>
                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    disabled={aiBusyField !== null}
                    onClick={async () => {
                      setAiBusyField('dialogue_new');
                      setAiError(null);
                      try {
                        const res = await requestFieldAssist<{
                          title: string;
                          type: DialogueType;
                          turns: Array<{ role: 'user' | 'assistant'; content: string }>;
                        }>('concept_dialogue_branch', {
                          title: card.title,
                          definition: card.definition,
                          dialogueType: 'boundary_probe',
                        });
                        if (res.turns?.length) {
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
                          patchCard({ dialogues: [...card.dialogues, newBranch] });
                        }
                      } catch (err) {
                        setAiError({
                          field: 'dialogue_new',
                          message: err instanceof Error ? err.message : 'AI 生成追问分支失败',
                        });
                      } finally {
                        setAiBusyField(null);
                      }
                    }}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 disabled:opacity-50 border border-blue-200 rounded-md transition-colors whitespace-nowrap"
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
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-slate-700 border border-slate-200 hover:bg-slate-50 rounded-md transition-colors whitespace-nowrap"
                  >
                    <MessageSquarePlus className="w-3.5 h-3.5" />
                    <span>手动新增</span>
                  </button>
                </div>
              </div>
              {aiError?.field === 'dialogue_new' && (
                <p className="text-xs text-red-700">{aiError.message}</p>
              )}

              {card.dialogues.map((branch, bIdx) => (
                <div
                  key={branch.id}
                  className="rounded-lg border border-slate-200 p-3.5 space-y-3 bg-white"
                >
                  <div className="flex flex-col sm:flex-row sm:items-center gap-2">
                    <input
                      type="text"
                      value={branch.title}
                      onChange={(e) => updateBranch(branch.id, { title: e.target.value })}
                      placeholder={`分支 ${bIdx + 1} 标题`}
                      className="flex-1 rounded-md border border-slate-200 px-2.5 py-1.5 text-xs font-medium text-slate-900 focus:border-blue-600 focus:outline-none"
                    />
                    <div className="flex items-center gap-1.5">
                      <select
                        value={branch.type}
                        onChange={(e) =>
                          updateBranch(branch.id, { type: e.target.value as DialogueType })
                        }
                        className="rounded-md border border-slate-200 bg-slate-50 px-2 py-1.5 text-xs text-slate-700 focus:border-blue-600 focus:outline-none"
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
                        className="p-1.5 text-slate-400 hover:text-red-600 rounded"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                  <p className="text-[11px] text-slate-500">
                    {DIALOGUE_TYPE_DESCRIPTIONS[branch.type]}
                  </p>

                  <div className="space-y-2.5">
                    {branch.turns.map((turn) => (
                      <div key={turn.id} className="space-y-1">
                        <div className="flex items-center justify-between text-[11px]">
                          <span
                            className={`font-semibold ${
                              turn.role === 'user' ? 'text-slate-700' : 'text-blue-700'
                            }`}
                          >
                            {turn.role === 'user' ? '追问者 (U)' : '严谨回答 (A)'}
                          </span>
                          <button
                            type="button"
                            onClick={() => removeTurn(branch.id, turn.id)}
                            className="text-slate-400 hover:text-red-600"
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
                          className={turn.role === 'assistant' ? 'bg-slate-50/70' : ''}
                        />
                      </div>
                    ))}
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                    <button
                      type="button"
                      onClick={() => addTurnPair(branch.id)}
                      className="inline-flex items-center gap-1 text-xs font-medium text-blue-700 hover:text-blue-900"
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
                        setAiBusyField(`branch_${branch.id}`);
                        setAiError(null);
                        try {
                          const historyText = branch.turns
                            .filter((t) => t.id !== lastUser.id && t.content.trim())
                            .map((t) => `${t.role === 'user' ? 'U' : 'A'}: ${t.content}`)
                            .join('\n');
                          const res = await requestFieldAssist<{ text: string }>(
                            'concept_dialogue_reply',
                            {
                              title: card.title,
                              definition: card.definition,
                              question: lastUser.content,
                              historyText,
                            }
                          );
                          if (res.text) {
                            const lastTurn = branch.turns[branch.turns.length - 1];
                            if (lastTurn && lastTurn.role === 'assistant' && !lastTurn.content.trim()) {
                              updateTurn(branch.id, lastTurn.id, res.text);
                            } else {
                              updateBranch(branch.id, {
                                turns: [
                                  ...branch.turns,
                                  { id: `t_ai_${Date.now()}`, role: 'assistant', content: res.text },
                                ],
                              });
                            }
                          }
                        } catch (err) {
                          setAiError({
                            field: `branch_${branch.id}`,
                            message: err instanceof Error ? err.message : 'AI 生成回答失败',
                          });
                        } finally {
                          setAiBusyField(null);
                        }
                      }}
                      className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 disabled:opacity-50 border border-blue-200 rounded-md transition-colors whitespace-nowrap"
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
                    <p className="text-xs text-red-700">{aiError.message}</p>
                  )}
                </div>
              ))}
            </section>

            {/* Danger zone */}
            <section className="pt-4 border-t border-slate-100 flex items-center justify-between">
              <span className="text-xs text-slate-400">本地编辑自动保存至草稿区</span>
              {!confirmDelete ? (
                <button
                  type="button"
                  onClick={() => setConfirmDelete(true)}
                  className="inline-flex items-center gap-1 text-xs font-medium text-slate-500 hover:text-red-700 transition-colors"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>删除此概念</span>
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
                    onClick={() => deleteConcept(card.id)}
                    className="px-2.5 py-1 text-xs font-medium text-white bg-red-600 hover:bg-red-700 rounded-md"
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
