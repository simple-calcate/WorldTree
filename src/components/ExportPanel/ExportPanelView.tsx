import {
  Check,
  Copy,
  Download,
  FileCode2,
  FolderInput,
  FolderOpen,
  FolderOutput,
  ShieldAlert,
  ShieldCheck,
  Upload,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  isTauriRuntime,
  pickDirectoryInTauri,
  type ImportedMarkdownPayload,
} from '../../bridge/tauriBridge';
import { buildExportDatasets } from '../../engine/exporter';
import { serializeConceptMarkdown, serializeLogicMarkdown } from '../../engine/parser';
import { useCorpusStore } from '../../store/useCorpusStore';

type DatasetTab = 'merged' | 'qa' | 'dialogues' | 'logic';

function triggerDownload(
  filename: string,
  content: string,
  mime = 'application/x-ndjson;charset=utf-8'
) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}

function detectMarkdownKind(
  filename: string,
  content: string,
  fallbackKind: 'concept' | 'logic'
): 'concept' | 'logic' {
  if (filename.toLowerCase().startsWith('logic_')) return 'logic';
  if (/^\s*category\s*:/m.test(content) && /##\s*分步推导/m.test(content)) return 'logic';
  if (/##\s*直白定义/m.test(content)) return 'concept';
  return fallbackKind;
}

export function ExportPanelView() {
  const concepts = useCorpusStore((s) => s.concepts);
  const logicCards = useCorpusStore((s) => s.logicCards);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const sandboxRootPath = useCorpusStore((s) => s.sandboxRootPath);
  const defaultExportDir = useCorpusStore((s) => s.defaultExportDir);

  const importCorpusDir = useCorpusStore((s) => s.importCorpusDir);
  const importMarkdownFiles = useCorpusStore((s) => s.importMarkdownFiles);
  const exportCorpusDir = useCorpusStore((s) => s.exportCorpusDir);
  const exportJsonlBundle = useCorpusStore((s) => s.exportJsonlBundle);
  const setWorkspaceDir = useCorpusStore((s) => s.setWorkspaceDir);

  const [datasetTab, setDatasetTab] = useState<DatasetTab>('merged');
  const [copied, setCopied] = useState(false);
  const [importKindDefault, setImportKindDefault] = useState<'concept' | 'logic'>('concept');
  const [sandboxNotice, setSandboxNotice] = useState<{ kind: 'ok' | 'err'; text: string } | null>(
    null
  );
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const isMountedRef = useRef(true);
  const copyTimerRef = useRef<number | null>(null);
  const downloadTimersRef = useRef<number[]>([]);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
      for (const timerId of downloadTimersRef.current) {
        window.clearTimeout(timerId);
      }
      downloadTimersRef.current = [];
    };
  }, []);

  const inTauri = isTauriRuntime();

  const bundle = useMemo(
    () => buildExportDatasets(concepts, logicCards, dagReport, validationReport),
    [concepts, logicCards, dagReport, validationReport]
  );

  const activeFile = useMemo(() => {
    switch (datasetTab) {
      case 'qa':
        return {
          filename: 'concepts_qa.jsonl',
          label: '概念定义与边界单轮问答',
          content: bundle.conceptsQaJsonl,
          count: bundle.stats.qaSamples,
        };
      case 'dialogues':
        return {
          filename: 'recursive_dialogues.jsonl',
          label: '多轮自由追问长对话',
          content: bundle.recursiveDialoguesJsonl,
          count: bundle.stats.dialogueSamples,
        };
      case 'logic':
        return {
          filename: 'logic_reasoning.jsonl',
          label: '逻辑与公理分步推导 (CoT)',
          content: bundle.logicReasoningJsonl,
          count: bundle.stats.logicSamples,
        };
      default:
        return {
          filename: 'dataset_merged.jsonl',
          label: '全量去重打乱合并集',
          content: bundle.datasetMergedJsonl,
          count: bundle.stats.mergedSamples,
        };
    }
  }, [bundle, datasetTab]);

  const parsedPreviewLines = useMemo(() => {
    if (!activeFile.content.trim()) return [];
    return activeFile.content
      .split('\n')
      .filter(Boolean)
      .slice(0, 6)
      .map((line) => {
        try {
          return JSON.stringify(JSON.parse(line), null, 2);
        } catch {
          return line;
        }
      });
  }, [activeFile.content]);

  const handleCopy = async () => {
    if (!activeFile.content) return;
    try {
      await navigator.clipboard.writeText(activeFile.content);
      if (!isMountedRef.current) return;
      setCopied(true);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        if (isMountedRef.current) setCopied(false);
      }, 1800);
    } catch {
      // Ignore clipboard permission errors
    }
  };

  const handleDownloadAll = async () => {
    setSandboxNotice(null);
    if (inTauri) {
      try {
        const res = await exportJsonlBundle();
        if (!isMountedRef.current) return;
        setSandboxNotice({
          kind: 'ok',
          text: `已将 4 份 JSONL 与 export_stats.json 导出至应用文档目录：${res.outDir || defaultExportDir || '沙盒文档目录'}`,
        });
      } catch (err) {
        if (!isMountedRef.current) return;
        setSandboxNotice({
          kind: 'err',
          text: err instanceof Error ? err.message : '导出 JSONL 到沙盒目录失败。',
        });
      }
      return;
    }

    for (const timerId of downloadTimersRef.current) {
      window.clearTimeout(timerId);
    }
    downloadTimersRef.current = [];

    if (bundle.datasetMergedJsonl) {
      triggerDownload('dataset_merged.jsonl', bundle.datasetMergedJsonl);
    }
    if (bundle.conceptsQaJsonl) {
      downloadTimersRef.current.push(
        window.setTimeout(() => triggerDownload('concepts_qa.jsonl', bundle.conceptsQaJsonl), 120)
      );
    }
    if (bundle.recursiveDialoguesJsonl) {
      downloadTimersRef.current.push(
        window.setTimeout(
          () => triggerDownload('recursive_dialogues.jsonl', bundle.recursiveDialoguesJsonl),
          240
        )
      );
    }
    if (bundle.logicReasoningJsonl) {
      downloadTimersRef.current.push(
        window.setTimeout(
          () => triggerDownload('logic_reasoning.jsonl', bundle.logicReasoningJsonl),
          360
        )
      );
    }
  };

  const handleImportFilesSelected = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    setSandboxNotice(null);
    try {
      const payloads: ImportedMarkdownPayload[] = await Promise.all(
        Array.from(fileList).map(async (f) => {
          const content = await f.text();
          return {
            kind: detectMarkdownKind(f.name, content, importKindDefault),
            filename: f.name,
            content,
          };
        })
      );
      if (!isMountedRef.current) return;
      const outcome = await importMarkdownFiles(payloads);
      if (!isMountedRef.current) return;
      setSandboxNotice({
        kind: 'ok',
        text: `已导入 ${outcome.concepts} 张概念卡片、${outcome.logic} 张逻辑推理卡片并重新计算拓扑层级。`,
      });
    } catch (err) {
      if (!isMountedRef.current) return;
      setSandboxNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : '导入 Markdown 文件失败。',
      });
    } finally {
      if (isMountedRef.current && fileInputRef.current) {
        fileInputRef.current.value = '';
      }
    }
  };

  const handleImportDirInTauri = async () => {
    setSandboxNotice(null);
    const picked = await pickDirectoryInTauri('选择包含 concepts/ 与 logic/ 的语料目录');
    if (!isMountedRef.current) return;
    if (!picked) {
      setSandboxNotice({
        kind: 'err',
        text: '未能打开系统目录选择器（Android 端请直接使用右侧「导入 .md 文件」选取文件）。',
      });
      return;
    }
    try {
      const res = await importCorpusDir(picked);
      if (!isMountedRef.current) return;
      setSandboxNotice({
        kind: 'ok',
        text: `已从目录导入 ${res.concepts} 张概念卡片与 ${res.logic} 张逻辑推理卡片。`,
      });
    } catch (err) {
      if (!isMountedRef.current) return;
      setSandboxNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : '导入目录失败。',
      });
    }
  };

  const handleExportMarkdownCorpus = async () => {
    setSandboxNotice(null);
    if (inTauri) {
      try {
        const res = await exportCorpusDir();
        if (!isMountedRef.current) return;
        if (res) {
          setSandboxNotice({
            kind: 'ok',
            text: `已导出 ${res.conceptsCount} 份概念 .md 与 ${res.logicCount} 份逻辑 .md 至：${res.targetDir}`,
          });
        }
      } catch (err) {
        if (!isMountedRef.current) return;
        setSandboxNotice({
          kind: 'err',
          text: err instanceof Error ? err.message : '导出语料目录失败。',
        });
      }
      return;
    }

    const bundleJson = {
      exportedAt: new Date().toISOString(),
      concepts: concepts.map((c) => ({
        path: `concepts/${c.id}.md`,
        content: serializeConceptMarkdown(c),
      })),
      logic: logicCards.map((l) => ({
        path: `logic/${l.id}.md`,
        content: serializeLogicMarkdown(l),
      })),
    };
    triggerDownload(
      `worldtree-markdown-corpus-${Date.now()}.json`,
      JSON.stringify(bundleJson, null, 2),
      'application/json;charset=utf-8'
    );
    setSandboxNotice({
      kind: 'ok',
      text: `已打包导出 ${concepts.length} 份概念卡片与 ${logicCards.length} 份逻辑卡片（JSON 归档）。`,
    });
  };

  const handleSwitchWorkspaceDir = async () => {
    const picked = await pickDirectoryInTauri('选择本地工作区目录');
    if (!isMountedRef.current || !picked) return;
    try {
      await setWorkspaceDir(picked);
      if (!isMountedRef.current) return;
      setSandboxNotice({ kind: 'ok', text: `已切换本地工作区目录至：${picked}` });
    } catch (err) {
      if (!isMountedRef.current) return;
      setSandboxNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : '切换工作区目录失败。',
      });
    }
  };

  const { stats } = bundle;

  return (
    <div className="flex-1 min-h-0 overflow-y-auto bg-[#f9f9ff]">
      <div className="max-w-6xl mx-auto px-3 sm:px-6 py-5 sm:py-8 space-y-5">
        {/* Top Title + Action */}
        <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-3">
          <div>
            <h1 className="font-display text-xl sm:text-2xl font-bold text-[#111c2d]">
              训练语料导出与沙盒管理
            </h1>
            <p className="mt-1 text-xs sm:text-sm text-[#44474e] max-w-2xl leading-relaxed">
              仅纳入本地通过结构与无环校验的高纯度卡片，编译为标准{' '}
              <code className="font-mono text-[#1b365d]">messages</code> 格式 JSONL 数据集，并支持应用沙盒{' '}
              <code className="font-mono text-[#1b365d]">.md</code> 导入导出。
            </p>
          </div>
          <button
            type="button"
            onClick={handleDownloadAll}
            disabled={stats.mergedSamples === 0}
            className="inline-flex items-center justify-center gap-2 px-4 py-2 text-xs sm:text-sm font-medium text-white bg-[#1b365d] hover:bg-[#002046] disabled:bg-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap shrink-0"
          >
            <Download className="w-4 h-4" />
            <span>{inTauri ? '导出 4 份 JSONL 到文档目录' : '导出全套 4 份 JSONL'}</span>
          </button>
        </div>

        {/* Sandbox Import / Export Panel */}
        <div className="bg-white border border-[#cbd5e1] rounded-[4px] p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="min-w-0">
              <h2 className="text-sm font-semibold text-[#111c2d]">
                本地沙盒存储与 Markdown 语料导入导出
              </h2>
              <p className="text-xs text-[#44474e] font-mono truncate mt-0.5">
                {inTauri
                  ? `沙盒工作区：${sandboxRootPath || 'appDataDir/workspace'}`
                  : '浏览器调试模式：草稿持久保存在 localStorage，支持导入本地 .md 文件'}
              </p>
            </div>
            {inTauri && (
              <button
                type="button"
                onClick={handleSwitchWorkspaceDir}
                className="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] whitespace-nowrap"
              >
                <FolderOpen className="w-3.5 h-3.5 text-[#1b365d]" />
                <span>切换工作区目录</span>
              </button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <select
              value={importKindDefault}
              onChange={(e) => setImportKindDefault(e.target.value as 'concept' | 'logic')}
              aria-label="默认导入卡片类型"
              className="rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] px-2.5 py-1.5 text-xs text-[#111c2d]"
            >
              <option value="concept">默认按概念卡导入</option>
              <option value="logic">默认按逻辑卡导入</option>
            </select>

            <input
              ref={fileInputRef}
              type="file"
              accept=".md,text/markdown"
              multiple
              onChange={(e) => handleImportFilesSelected(e.target.files)}
              className="hidden"
            />
            <button
              type="button"
              onClick={() => fileInputRef.current?.click()}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#002046] bg-[#eff6ff] border border-[#1b365d]/30 hover:bg-[#1b365d] hover:text-white rounded-[4px] transition-colors whitespace-nowrap"
            >
              <Upload className="w-3.5 h-3.5" />
              <span>导入 .md 文件</span>
            </button>

            {inTauri && (
              <button
                type="button"
                onClick={handleImportDirInTauri}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
              >
                <FolderInput className="w-3.5 h-3.5 text-[#1b365d]" />
                <span>从目录导入语料</span>
              </button>
            )}

            <button
              type="button"
              onClick={handleExportMarkdownCorpus}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
            >
              <FolderOutput className="w-3.5 h-3.5 text-[#134e4a]" />
              <span>{inTauri ? '导出 .md 目录到文档区' : '打包导出 .md 语料'}</span>
            </button>
          </div>

          {sandboxNotice && (
            <div
              className={`rounded-[4px] border px-3 py-2 text-xs break-all ${
                sandboxNotice.kind === 'ok'
                  ? 'bg-[#f0fdf4] border-[#134e4a]/40 text-[#134e4a]'
                  : 'bg-[#fff1f2] border-[#be123c] text-[#be123c]'
              }`}
            >
              {sandboxNotice.text}
            </div>
          )}
        </div>

        {/* Validation Status Banner */}
        <div
          className={`rounded-[4px] border px-4 py-3 flex flex-wrap items-center justify-between gap-2 text-xs sm:text-sm ${
            validationReport.canSubmit
              ? 'bg-[#f0fdf4] border-[#134e4a]/40 text-[#134e4a]'
              : 'bg-[#fff1f2] border-[#be123c] text-[#be123c]'
          }`}
        >
          <div className="flex items-center gap-2 min-w-0">
            {validationReport.canSubmit ? (
              <ShieldCheck className="w-4 h-4 shrink-0" />
            ) : (
              <ShieldAlert className="w-4 h-4 shrink-0" />
            )}
            <span>
              {validationReport.canSubmit
                ? '全库无循环依赖，所有卡片均已通过格式校验并纳入导出范围。'
                : `检测到 ${validationReport.errorCount} 处阻断错误（含 ${dagReport.cycles.length} 条循环依赖），异常卡片已在导出时自动剔除。`}
            </span>
          </div>
          <span className="text-xs font-mono tabular-nums opacity-90">
            通过概念 {stats.validConcepts}/{stats.totalConcepts} · 推理题{' '}
            {stats.validLogicCards}/{stats.totalLogicCards}
          </span>
        </div>

        {/* Clean Hairline Metric Grid */}
        <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-px bg-[#e2e8f0] border border-[#cbd5e1] rounded-[4px] overflow-hidden">
          {[
            { label: '有效概念节点', value: `${stats.validConcepts}`, sub: `含锚点 ${stats.anchorCount}` },
            { label: '最大拓扑深度', value: `L${stats.maxDepth}`, sub: '动态算法计算' },
            { label: '待定义红链', value: `${stats.redLinkCount}`, sub: '临时 L0 叶子' },
            { label: '逻辑推理题', value: `${stats.validLogicCards}`, sub: '显式 CoT 推导' },
            { label: '多轮对话轮次', value: `${stats.totalDialogueTurns}`, sub: `${stats.dialogueSamples} 条分支` },
            { label: '粗估 Token 量', value: `${stats.estimatedTokens.toLocaleString()}`, sub: `共 ${stats.mergedSamples} 条样本` },
          ].map((metric) => (
            <div key={metric.label} className="p-3.5 sm:p-4 bg-white min-w-0">
              <div className="text-xs text-[#44474e] truncate">{metric.label}</div>
              <div className="mt-1 font-mono text-lg sm:text-xl font-bold text-[#111c2d] tabular-nums">
                {metric.value}
              </div>
              <div className="mt-0.5 text-[11px] text-[#44474e] tabular-nums truncate">
                {metric.sub}
              </div>
            </div>
          ))}
        </div>

        {/* Dataset File Selector & Live Preview */}
        <div className="bg-white border border-[#cbd5e1] rounded-[4px] overflow-hidden">
          <div className="px-3.5 sm:px-5 py-3 border-b border-[#cbd5e1] flex flex-wrap items-center justify-between gap-2.5">
            <div className="flex items-center gap-1 p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px] overflow-x-auto max-w-full">
              {(
                [
                  { id: 'merged', label: `dataset_merged.jsonl (${stats.mergedSamples})` },
                  { id: 'qa', label: `concepts_qa.jsonl (${stats.qaSamples})` },
                  { id: 'dialogues', label: `recursive_dialogues.jsonl (${stats.dialogueSamples})` },
                  { id: 'logic', label: `logic_reasoning.jsonl (${stats.logicSamples})` },
                ] as Array<{ id: DatasetTab; label: string }>
              ).map((tab) => (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setDatasetTab(tab.id)}
                  className={`px-2.5 py-1 text-xs font-mono rounded-[4px] transition-colors whitespace-nowrap tabular-nums ${
                    datasetTab === tab.id
                      ? 'bg-[#1b365d] text-white font-medium'
                      : 'text-[#44474e] hover:text-[#111c2d]'
                  }`}
                >
                  {tab.label}
                </button>
              ))}
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={handleCopy}
                disabled={!activeFile.content}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] transition-colors whitespace-nowrap"
              >
                {copied ? (
                  <Check className="w-3.5 h-3.5 text-[#134e4a]" />
                ) : (
                  <Copy className="w-3.5 h-3.5" />
                )}
                <span>{copied ? '已复制' : '复制内容'}</span>
              </button>
              <button
                type="button"
                onClick={() => triggerDownload(activeFile.filename, activeFile.content)}
                disabled={!activeFile.content}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] disabled:bg-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap"
              >
                <Download className="w-3.5 h-3.5" />
                <span>下载此文件</span>
              </button>
            </div>
          </div>

          <div className="p-4 sm:p-5 bg-[#111c2d] text-[#f9f9ff] min-w-0">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-[#cbd5e1] mb-3">
              <span className="inline-flex items-center gap-1.5 min-w-0">
                <FileCode2 className="w-3.5 h-3.5 shrink-0" />
                <span className="truncate">
                  {activeFile.filename} — {activeFile.label}
                </span>
              </span>
              <span className="font-mono tabular-nums shrink-0">
                展示前 {Math.min(6, activeFile.count)} / {activeFile.count} 条样本
              </span>
            </div>

            {parsedPreviewLines.length === 0 ? (
              <p className="text-xs text-[#cbd5e1] py-8 text-center">
                当前分类下暂无可导出的有效样本。
              </p>
            ) : (
              <div className="space-y-3 max-h-[420px] overflow-y-auto pr-1 min-w-0">
                {parsedPreviewLines.map((formatted, idx) => (
                  <pre
                    key={idx}
                    className="rounded-[4px] bg-[#002046]/60 border border-[#cbd5e1]/20 p-3 font-mono text-xs leading-relaxed text-[#f9f9ff] overflow-x-auto max-w-full"
                  >
                    {formatted}
                  </pre>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
