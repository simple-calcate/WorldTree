import { Check, Copy, Download, FileCode2, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useMemo, useState } from 'react';
import { buildExportDatasets } from '../../engine/exporter';
import { useCorpusStore } from '../../store/useCorpusStore';

type DatasetTab = 'merged' | 'qa' | 'dialogues' | 'logic';

function triggerDownload(filename: string, content: string, mime = 'application/x-ndjson;charset=utf-8') {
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

export function ExportPanelView() {
  const concepts = useCorpusStore((s) => s.concepts);
  const logicCards = useCorpusStore((s) => s.logicCards);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const validationReport = useCorpusStore((s) => s.validationReport);

  const [datasetTab, setDatasetTab] = useState<DatasetTab>('merged');
  const [copied, setCopied] = useState(false);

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
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Ignore clipboard permission errors
    }
  };

  const handleDownloadAll = () => {
    if (bundle.datasetMergedJsonl) {
      triggerDownload('dataset_merged.jsonl', bundle.datasetMergedJsonl);
    }
    if (bundle.conceptsQaJsonl) {
      setTimeout(() => triggerDownload('concepts_qa.jsonl', bundle.conceptsQaJsonl), 120);
    }
    if (bundle.recursiveDialoguesJsonl) {
      setTimeout(
        () => triggerDownload('recursive_dialogues.jsonl', bundle.recursiveDialoguesJsonl),
        240
      );
    }
    if (bundle.logicReasoningJsonl) {
      setTimeout(
        () => triggerDownload('logic_reasoning.jsonl', bundle.logicReasoningJsonl),
        360
      );
    }
  };

  const { stats } = bundle;

  return (
    <div className="flex-1 min-h-0 overflow-y-auto bg-slate-50">
      <div className="max-w-6xl mx-auto px-4 sm:px-6 py-6 sm:py-8 space-y-6">
        {/* Top Title + Action */}
        <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
          <div>
            <h1 className="font-display text-xl sm:text-2xl font-bold text-slate-950">
              大模型训练语料一键导出
            </h1>
            <p className="mt-1 text-sm text-slate-600 max-w-2xl leading-relaxed">
              仅纳入本地通过结构与无环校验的高纯度卡片，自动编译为兼容主流开源大模型 SFT 与继续预训练的标准 <code className="font-mono text-slate-800">messages</code> 格式 JSONL 数据集。
            </p>
          </div>
          <button
            type="button"
            onClick={handleDownloadAll}
            disabled={stats.mergedSamples === 0}
            className="inline-flex items-center justify-center gap-2 px-4 py-2.5 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 disabled:bg-slate-300 rounded-lg transition-colors whitespace-nowrap shrink-0"
          >
            <Download className="w-4 h-4" />
            <span>导出全套 4 份 JSONL</span>
          </button>
        </div>

        {/* Validation Status Banner */}
        <div
          className={`rounded-xl border px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-sm ${
            validationReport.canSubmit
              ? 'bg-emerald-50/70 border-emerald-200 text-emerald-950'
              : 'bg-amber-50 border-amber-200 text-amber-950'
          }`}
        >
          <div className="flex items-center gap-2.5">
            {validationReport.canSubmit ? (
              <ShieldCheck className="w-4 h-4 text-emerald-700 shrink-0" />
            ) : (
              <ShieldAlert className="w-4 h-4 text-amber-700 shrink-0" />
            )}
            <span>
              {validationReport.canSubmit
                ? '全库无循环依赖，所有卡片均已通过格式校验并纳入导出范围。'
                : `检测到 ${validationReport.errorCount} 处阻断错误（含 ${dagReport.cycles.length} 条循环依赖），异常卡片已在导出时自动剔除。`}
            </span>
          </div>
          <span className="text-xs font-mono tabular-nums opacity-80">
            通过概念 {stats.validConcepts}/{stats.totalConcepts} · 通过推理题{' '}
            {stats.validLogicCards}/{stats.totalLogicCards}
          </span>
        </div>

        {/* Clean Single-Elevation Metric Grid */}
        <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 bg-white border border-slate-200 rounded-xl divide-y md:divide-y-0 divide-x divide-slate-200 overflow-hidden">
          {[
            { label: '有效概念节点', value: `${stats.validConcepts}`, sub: `含锚点 ${stats.anchorCount}` },
            { label: '最大拓扑深度', value: `L${stats.maxDepth}`, sub: '动态算法计算' },
            { label: '待定义红链', value: `${stats.redLinkCount}`, sub: '临时 L0 叶子' },
            { label: '逻辑推理题', value: `${stats.validLogicCards}`, sub: '显式 CoT 推导' },
            { label: '多轮对话轮次', value: `${stats.totalDialogueTurns}`, sub: `${stats.dialogueSamples} 条分支` },
            { label: '粗估 Token 量', value: `${stats.estimatedTokens.toLocaleString()}`, sub: `共 ${stats.mergedSamples} 条样本` },
          ].map((metric) => (
            <div key={metric.label} className="p-4">
              <div className="text-xs text-slate-500">{metric.label}</div>
              <div className="mt-1 font-mono text-xl font-bold text-slate-950 tabular-nums">
                {metric.value}
              </div>
              <div className="mt-0.5 text-[11px] text-slate-500 tabular-nums">{metric.sub}</div>
            </div>
          ))}
        </div>

        {/* Dataset File Selector & Live Preview */}
        <div className="bg-white border border-slate-200 rounded-xl overflow-hidden">
          <div className="px-4 sm:px-5 py-3 border-b border-slate-200 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-1 p-0.5 bg-slate-100 rounded-lg overflow-x-auto max-w-full">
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
                  className={`px-3 py-1.5 text-xs font-mono rounded-md transition-colors whitespace-nowrap tabular-nums ${
                    datasetTab === tab.id
                      ? 'bg-white text-slate-950 font-medium shadow-2xs'
                      : 'text-slate-600 hover:text-slate-900'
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
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 hover:bg-slate-50 rounded-lg transition-colors whitespace-nowrap"
              >
                {copied ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                <span>{copied ? '已复制' : '复制内容'}</span>
              </button>
              <button
                type="button"
                onClick={() => triggerDownload(activeFile.filename, activeFile.content)}
                disabled={!activeFile.content}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white bg-slate-900 hover:bg-slate-800 disabled:bg-slate-300 rounded-lg transition-colors whitespace-nowrap"
              >
                <Download className="w-3.5 h-3.5" />
                <span>下载此文件</span>
              </button>
            </div>
          </div>

          <div className="p-4 sm:p-5 bg-slate-950 text-slate-100">
            <div className="flex items-center justify-between text-xs text-slate-400 mb-3">
              <span className="inline-flex items-center gap-1.5">
                <FileCode2 className="w-3.5 h-3.5" />
                <span>
                  {activeFile.filename} — {activeFile.label}
                </span>
              </span>
              <span className="tabular-nums">
                展示前 {Math.min(6, activeFile.count)} / {activeFile.count} 条样本
              </span>
            </div>

            {parsedPreviewLines.length === 0 ? (
              <p className="text-xs text-slate-400 py-8 text-center">
                当前分类下暂无可导出的有效样本。
              </p>
            ) : (
              <div className="space-y-3 max-h-[460px] overflow-y-auto pr-1">
                {parsedPreviewLines.map((formatted, idx) => (
                  <pre
                    key={idx}
                    className="rounded-lg bg-slate-900 border border-slate-800 p-3.5 font-mono text-xs leading-relaxed text-slate-200 overflow-x-auto"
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
