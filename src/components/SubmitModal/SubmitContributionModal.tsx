import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  GitPullRequest,
  History,
  KeyRound,
  Loader2,
  RefreshCw,
  RotateCcw,
  Settings2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { computeLineDiff } from '../../engine/diff';
import type { ContributionRecord, GitPlatform, SubmitPipelineStep } from '../../engine/types';
import { useCorpusStore } from '../../store/useCorpusStore';

type ModalTab = 'submit' | 'repo' | 'history';

export function SubmitContributionModal() {
  const open = useCorpusStore((s) => s.submitModalOpen);
  const setOpen = useCorpusStore((s) => s.setSubmitModalOpen);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const repoConfig = useCorpusStore((s) => s.repoConfig);
  const contributions = useCorpusStore((s) => s.contributions);

  const updateRepoConfig = useCorpusStore((s) => s.updateRepoConfig);
  const applySyncedSnapshot = useCorpusStore((s) => s.applySyncedSnapshot);
  const markDraftsCommitted = useCorpusStore((s) => s.markDraftsCommitted);
  const revertAllDrafts = useCorpusStore((s) => s.revertAllDrafts);
  const resetToSeedCorpus = useCorpusStore((s) => s.resetToSeedCorpus);

  const [tab, setTab] = useState<ModalTab>('submit');
  const [expandedPath, setExpandedPath] = useState<string | null>(null);
  const [prTitle, setPrTitle] = useState('');

  // Pipeline state
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState('');
  const [submitSuccess, setSubmitSuccess] = useState<{
    prUrl: string;
    prNumber?: number;
    branchName: string;
  } | null>(null);
  const [steps, setSteps] = useState<SubmitPipelineStep[]>([]);

  // Sync state
  const [syncing, setSyncing] = useState(false);
  const [syncMessage, setSyncMessage] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  // GitHub OAuth Device Flow state
  const [deviceFlow, setDeviceFlow] = useState<{
    userCode: string;
    verificationUri: string;
    deviceCode: string;
    interval: number;
    polling: boolean;
  } | null>(null);
  const [deviceFlowError, setDeviceFlowError] = useState('');
  const pollTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (pollTimerRef.current) window.clearInterval(pollTimerRef.current);
    };
  }, []);

  useEffect(() => {
    if (open) {
      setSubmitError('');
      setSubmitSuccess(null);
      if (draftChanges.length > 0 && !prTitle) {
        const titles = draftChanges
          .slice(0, 3)
          .map((d) => d.title)
          .join('、');
        setPrTitle(
          `语料贡献：${titles}${draftChanges.length > 3 ? ` 等 ${draftChanges.length} 项更新` : ''}`
        );
      }
    }
  }, [open, draftChanges.length]);

  const generatedPrBody = useMemo(() => {
    const added = draftChanges.filter((c) => c.action === 'added');
    const modified = draftChanges.filter((c) => c.action === 'modified');
    const deleted = draftChanges.filter((c) => c.action === 'deleted');
    const redLinkPreview = dagReport.redLinks
      .slice(0, 8)
      .map((r) => `- \`[[${r.term}]]\`（被引用 ${r.citationCount} 次）`)
      .join('\n');

    return [
      '## 语料变更摘要',
      added.length ? `- 新增卡片 (${added.length})：${added.map((c) => `\`${c.title}\``).join('、')}` : '',
      modified.length ? `- 修改卡片 (${modified.length})：${modified.map((c) => `\`${c.title}\``).join('、')}` : '',
      deleted.length ? `- 删除卡片 (${deleted.length})：${deleted.map((c) => `\`${c.title}\``).join('、')}` : '',
      '',
      '## 本地 DAG 无环与格式校验报告',
      `- 循环依赖检测：**通过（0 条闭环）**`,
      `- 阻断性格式错误：**0 项**`,
      `- 当前动态最大拓扑深度：**L${dagReport.maxDepth}**`,
      `- 风格建议提醒：${validationReport.warningCount} 条`,
      '',
      dagReport.redLinks.length > 0
        ? `## 当前待认领红链词条（共 ${dagReport.redLinks.length} 项）\n${redLinkPreview}`
        : '## 红链状态\n当前所有被引用的底层概念均已定义完毕。',
    ]
      .filter(Boolean)
      .join('\n');
  }, [draftChanges, dagReport, validationReport]);

  if (!open) return null;

  const isRepoConfigured = Boolean(repoConfig.owner.trim() && repoConfig.repo.trim());
  const isAuthorized = Boolean(repoConfig.token.trim());

  const handleStartDeviceFlow = async () => {
    setDeviceFlowError('');
    if (!repoConfig.oauthClientId.trim()) {
      setDeviceFlowError('请先填写 GitHub OAuth App 的 Client ID，或直接使用下方 Personal Access Token。');
      return;
    }

    try {
      const res = await fetch('/api/github/device-code', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ clientId: repoConfig.oauthClientId.trim() }),
      });
      const data = (await res.json()) as {
        user_code?: string;
        verification_uri?: string;
        device_code?: string;
        interval?: number;
        error?: string;
      };
      if (!res.ok || !data.user_code || !data.device_code) {
        setDeviceFlowError(data.error || '无法发起设备码授权，请核对 Client ID。');
        return;
      }

      const intervalMs = Math.max(5, data.interval || 5) * 1000;
      setDeviceFlow({
        userCode: data.user_code,
        verificationUri: data.verification_uri || 'https://github.com/login/device',
        deviceCode: data.device_code,
        interval: intervalMs,
        polling: true,
      });

      if (pollTimerRef.current) window.clearInterval(pollTimerRef.current);
      pollTimerRef.current = window.setInterval(async () => {
        try {
          const pollRes = await fetch('/api/github/device-token', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              clientId: repoConfig.oauthClientId.trim(),
              deviceCode: data.device_code,
            }),
          });
          const pollData = (await pollRes.json()) as {
            status?: string;
            accessToken?: string;
            username?: string;
            error?: string;
          };
          if (pollData.status === 'authorized' && pollData.accessToken) {
            if (pollTimerRef.current) window.clearInterval(pollTimerRef.current);
            updateRepoConfig({
              token: pollData.accessToken,
              username: pollData.username || '',
            });
            setDeviceFlow(null);
          } else if (pollData.status === 'failed') {
            if (pollTimerRef.current) window.clearInterval(pollTimerRef.current);
            setDeviceFlowError(pollData.error || '授权已超时取消，请重试。');
            setDeviceFlow(null);
          }
        } catch {
          // Keep polling on transient network blip
        }
      }, intervalMs);
    } catch {
      setDeviceFlowError('连接授权服务失败，请检查网络连接。');
    }
  };

  const handleSyncFromRemote = async () => {
    setSyncing(true);
    setSyncMessage(null);
    try {
      const res = await fetch('/api/git/sync', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          platform: repoConfig.platform,
          owner: repoConfig.owner.trim(),
          repo: repoConfig.repo.trim(),
          baseBranch: repoConfig.baseBranch.trim() || 'main',
          conceptsDir: repoConfig.conceptsDir.trim() || 'concepts',
          logicDir: repoConfig.logicDir.trim() || 'logic',
          token: repoConfig.token.trim(),
        }),
      });
      const data = (await res.json()) as {
        concepts?: Array<{ id: string; content: string }>;
        logic?: Array<{ id: string; content: string }>;
        error?: string;
      };
      if (!res.ok) {
        setSyncMessage({ kind: 'err', text: data.error || '同步远端快照失败。' });
      } else {
        applySyncedSnapshot(data.concepts || [], data.logic || []);
        setSyncMessage({
          kind: 'ok',
          text: `同步成功：拉取 ${data.concepts?.length || 0} 张概念卡片、${data.logic?.length || 0} 张逻辑推理卡片。`,
        });
      }
    } catch {
      setSyncMessage({ kind: 'err', text: '网络异常，无法连接远端仓库，当前可继续离线编辑。' });
    } finally {
      setSyncing(false);
    }
  };

  const handleOneClickSubmit = async () => {
    if (!validationReport.canSubmit || draftChanges.length === 0) return;
    if (!isRepoConfigured || !isAuthorized) {
      setTab('repo');
      return;
    }

    setSubmitting(true);
    setSubmitError('');
    setSubmitSuccess(null);

    const initialSteps: SubmitPipelineStep[] = [
      { key: 'auth', label: '核验账号授权状态', status: 'running' },
      { key: 'fork', label: '检查或自动 Fork 上游仓库', status: 'pending' },
      { key: 'branch', label: '同步主干最新 SHA 并新建分支', status: 'pending' },
      { key: 'commit', label: '通过 REST API 写入变更 Markdown', status: 'pending' },
      { key: 'pr', label: '自动发起附带校验报告的 Pull Request', status: 'pending' },
    ];
    setSteps(initialSteps);

    try {
      const res = await fetch('/api/git/submit-pr', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          platform: repoConfig.platform,
          owner: repoConfig.owner.trim(),
          repo: repoConfig.repo.trim(),
          baseBranch: repoConfig.baseBranch.trim() || 'main',
          token: repoConfig.token.trim(),
          prTitle: prTitle.trim() || `语料贡献：更新 ${draftChanges.length} 张卡片`,
          prBody: generatedPrBody,
          branchSlug: draftChanges[0]?.cardId || 'corpus',
          changes: draftChanges.map((d) => ({
            path: d.path,
            action: d.action,
            afterContent: d.afterContent,
          })),
        }),
      });

      const data = (await res.json()) as {
        success?: boolean;
        username?: string;
        branchName?: string;
        prUrl?: string;
        prNumber?: number;
        steps?: Array<{ key: string; label: string; detail: string }>;
        error?: string;
      };

      if (!res.ok || !data.success) {
        setSubmitError(data.error || '自动化提交流水线执行失败，本地草稿未丢失。');
        setSteps((prev) =>
          prev.map((s) => (s.status === 'running' ? { ...s, status: 'error' } : s))
        );
      } else {
        setSteps(
          (data.steps || []).map((s) => ({
            key: s.key,
            label: s.label,
            detail: s.detail,
            status: 'done',
          }))
        );
        if (data.username && data.username !== repoConfig.username) {
          updateRepoConfig({ username: data.username });
        }
        const record: ContributionRecord = {
          id: `contrib_${Date.now()}`,
          timestamp: new Date().toISOString(),
          platform: repoConfig.platform,
          repoFullName: `${repoConfig.owner}/${repoConfig.repo}`,
          branchName: data.branchName || '',
          prUrl: data.prUrl || '',
          prNumber: data.prNumber,
          title: prTitle.trim() || `语料贡献：${draftChanges.length} 项改动`,
          changedCount: draftChanges.length,
          status: 'submitted',
        };
        markDraftsCommitted(record);
        setSubmitSuccess({
          prUrl: data.prUrl || '',
          prNumber: data.prNumber,
          branchName: data.branchName || '',
        });
      }
    } catch {
      setSubmitError('提交时网络中断，你的所有本地草稿均安全保留，恢复网络后可随时重试。');
    } finally {
      setSubmitting(false);
    }
  };

  const handleExportLocalPatch = () => {
    const patchBundle = {
      generatedAt: new Date().toISOString(),
      prTitle: prTitle.trim() || `语料贡献：${draftChanges.length} 项更新`,
      prBody: generatedPrBody,
      changes: draftChanges.map((c) => ({
        path: c.path,
        action: c.action,
        content: c.afterContent,
      })),
    };
    const blob = new Blob([JSON.stringify(patchBundle, null, 2)], {
      type: 'application/json;charset=utf-8',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `corpus-contribution-${Date.now()}.json`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/45 p-3 sm:p-6">
      <div className="w-full max-w-3xl max-h-[90vh] bg-white rounded-xl border border-slate-200 shadow-2xl flex flex-col overflow-hidden">
        {/* Header */}
        <div className="px-5 py-4 border-b border-slate-200 flex items-center justify-between gap-4 shrink-0">
          <div>
            <h2 className="font-display text-lg font-bold text-slate-950">
              本地优先同步与一键提交贡献
            </h2>
            <p className="text-xs text-slate-500 mt-0.5">
              全程通过 GitHub / Gitee REST API 自动完成 Fork、建分支、写入文件与发起 PR，无需命令行操作。
            </p>
          </div>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label="关闭窗口"
            className="p-2 text-slate-500 hover:text-slate-900 hover:bg-slate-100 rounded-lg"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="px-5 border-b border-slate-200 flex items-center gap-6 text-sm shrink-0 bg-slate-50/50">
          {(
            [
              { id: 'submit', label: `变更与一键提交 (${draftChanges.length})`, icon: GitPullRequest },
              { id: 'repo', label: '仓库与授权配置', icon: Settings2 },
              { id: 'history', label: `我的贡献记录 (${contributions.length})`, icon: History },
            ] as Array<{ id: ModalTab; label: string; icon: typeof GitPullRequest }>
          ).map((t) => {
            const Icon = t.icon;
            const active = tab === t.id;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className={`relative py-3 inline-flex items-center gap-1.5 text-xs sm:text-sm font-medium whitespace-nowrap transition-colors ${
                  active ? 'text-blue-700' : 'text-slate-600 hover:text-slate-950'
                }`}
              >
                <Icon className="w-4 h-4" />
                <span className="tabular-nums">{t.label}</span>
                {active && (
                  <span className="absolute bottom-0 left-0 right-0 h-0.5 bg-blue-700" />
                )}
              </button>
            );
          })}
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {tab === 'submit' && (
            <>
              {/* Validation Gate */}
              {!validationReport.canSubmit ? (
                <div className="rounded-lg border border-red-200 bg-red-50 p-4 space-y-2">
                  <div className="flex items-center gap-2 text-sm font-semibold text-red-900">
                    <AlertTriangle className="w-4 h-4 text-red-600 shrink-0" />
                    <span>提交已阻止：本地质检发现 {validationReport.errorCount} 处阻断错误</span>
                  </div>
                  <ul className="space-y-1 text-xs text-red-800 pl-6 list-disc">
                    {validationReport.issues
                      .filter((i) => i.severity === 'error')
                      .slice(0, 6)
                      .map((err) => (
                        <li key={err.id}>
                          <strong>{err.cardTitle}</strong>：{err.message}
                        </li>
                      ))}
                  </ul>
                </div>
              ) : (
                <div className="rounded-lg border border-emerald-200 bg-emerald-50/70 px-4 py-3 flex items-center gap-2.5 text-xs text-emerald-950">
                  <CheckCircle2 className="w-4 h-4 text-emerald-600 shrink-0" />
                  <span>
                    本地 DAG 无环校验与格式检查全部通过（当前最大深度 L{dagReport.maxDepth}，0 条循环定义）。
                  </span>
                </div>
              )}

              {/* Success Notice */}
              {submitSuccess && (
                <div className="rounded-lg border border-blue-200 bg-blue-50 p-4 space-y-2">
                  <div className="flex items-center gap-2 text-sm font-semibold text-blue-950">
                    <CheckCircle2 className="w-4 h-4 text-blue-700 shrink-0" />
                    <span>
                      Pull Request #{submitSuccess.prNumber} 已自动创建成功！
                    </span>
                  </div>
                  <p className="text-xs text-blue-900">
                    贡献分支：<code className="font-mono">{submitSuccess.branchName}</code>
                  </p>
                  {submitSuccess.prUrl && (
                    <a
                      href={submitSuccess.prUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1.5 text-xs font-semibold text-blue-700 hover:underline"
                    >
                      <span>打开 Pull Request 页面查看审核进度</span>
                      <ExternalLink className="w-3.5 h-3.5" />
                    </a>
                  )}
                </div>
              )}

              {submitError && (
                <div className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-xs text-red-900">
                  {submitError}
                </div>
              )}

              {/* Pipeline Progress */}
              {steps.length > 0 && (
                <div className="rounded-lg border border-slate-200 p-4 space-y-2.5">
                  <div className="text-xs font-semibold text-slate-700">自动化提交流水线进度</div>
                  {steps.map((s) => (
                    <div key={s.key} className="flex items-center justify-between gap-2 text-xs">
                      <div className="flex items-center gap-2">
                        {s.status === 'running' && (
                          <Loader2 className="w-3.5 h-3.5 text-blue-600 animate-spin" />
                        )}
                        {s.status === 'done' && (
                          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-600" />
                        )}
                        {s.status === 'error' && (
                          <AlertTriangle className="w-3.5 h-3.5 text-red-600" />
                        )}
                        {s.status === 'pending' && (
                          <span className="w-3.5 h-3.5 rounded-full border border-slate-300 inline-block" />
                        )}
                        <span className="text-slate-800">{s.label}</span>
                      </div>
                      {s.detail && <span className="font-mono text-slate-500">{s.detail}</span>}
                    </div>
                  ))}
                </div>
              )}

              {/* Draft Changes List */}
              {draftChanges.length === 0 ? (
                <div className="rounded-lg border border-dashed border-slate-200 py-10 text-center">
                  <p className="text-sm font-medium text-slate-700">当前没有未提交的本地草稿变更</p>
                  <p className="mt-1 text-xs text-slate-500">
                    在图谱工作台编辑概念或认领红链后，所有改动会自动汇集到这里。
                  </p>
                </div>
              ) : (
                <div className="space-y-4">
                  <div>
                    <label className="block text-xs font-medium text-slate-700 mb-1">
                      本次贡献标题（PR Title）
                    </label>
                    <input
                      type="text"
                      value={prTitle}
                      onChange={(e) => setPrTitle(e.target.value)}
                      className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-900 focus:border-blue-600 focus:outline-none"
                    />
                  </div>

                  <div>
                    <div className="flex items-center justify-between mb-2">
                      <span className="text-xs font-semibold text-slate-700">
                        变更文件清单（{draftChanges.length} 份）
                      </span>
                      <button
                        type="button"
                        onClick={revertAllDrafts}
                        className="inline-flex items-center gap-1 text-xs text-slate-500 hover:text-red-700"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>全部撤销草稿</span>
                      </button>
                    </div>

                    <div className="border border-slate-200 rounded-lg divide-y divide-slate-200 overflow-hidden">
                      {draftChanges.map((ch) => {
                        const isExpanded = expandedPath === ch.path;
                        const lines = isExpanded
                          ? computeLineDiff(ch.beforeContent, ch.afterContent)
                          : [];
                        return (
                          <div key={ch.path}>
                            <button
                              type="button"
                              onClick={() => setExpandedPath(isExpanded ? null : ch.path)}
                              className="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left hover:bg-slate-50 text-xs"
                            >
                              <div className="flex items-center gap-2 min-w-0">
                                {isExpanded ? (
                                  <ChevronDown className="w-3.5 h-3.5 text-slate-400 shrink-0" />
                                ) : (
                                  <ChevronRight className="w-3.5 h-3.5 text-slate-400 shrink-0" />
                                )}
                                <span className="font-medium text-slate-900 truncate">
                                  {ch.title}
                                </span>
                                <span className="font-mono text-slate-400 truncate">{ch.path}</span>
                              </div>
                              <span
                                className={`shrink-0 font-medium ${
                                  ch.action === 'added'
                                    ? 'text-emerald-700'
                                    : ch.action === 'deleted'
                                      ? 'text-red-700'
                                      : 'text-amber-700'
                                }`}
                              >
                                {ch.action === 'added'
                                  ? '新增'
                                  : ch.action === 'deleted'
                                    ? '删除'
                                    : '修改'}
                              </span>
                            </button>
                            {isExpanded && (
                              <div className="border-t border-slate-100 bg-slate-50 font-mono text-[11px] max-h-56 overflow-y-auto">
                                {lines.map((line, i) => (
                                  <div
                                    key={i}
                                    className={`px-3 py-0.5 whitespace-pre-wrap break-all ${
                                      line.type === 'added'
                                        ? 'bg-emerald-50 text-emerald-950'
                                        : line.type === 'removed'
                                          ? 'bg-red-50 text-red-950'
                                          : 'text-slate-600'
                                    }`}
                                  >
                                    <span className="inline-block w-4 select-none opacity-60">
                                      {line.type === 'added'
                                        ? '+'
                                        : line.type === 'removed'
                                          ? '-'
                                          : ' '}
                                    </span>
                                    {line.text || ' '}
                                  </div>
                                ))}
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>

                  {/* Auto-generated PR Body Preview */}
                  <div>
                    <span className="block text-xs font-semibold text-slate-700 mb-1.5">
                      程序自动生成的 PR 校验报告正文
                    </span>
                    <pre className="rounded-lg border border-slate-200 bg-slate-50 p-3 font-mono text-xs text-slate-700 whitespace-pre-wrap leading-relaxed max-h-40 overflow-y-auto">
                      {generatedPrBody}
                    </pre>
                  </div>
                </div>
              )}
            </>
          )}

          {tab === 'repo' && (
            <div className="space-y-6">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    托管平台（零硬编码可切换）
                  </label>
                  <div className="grid grid-cols-2 p-0.5 bg-slate-100 rounded-lg">
                    {(['github', 'gitee'] as GitPlatform[]).map((p) => (
                      <button
                        key={p}
                        type="button"
                        onClick={() => updateRepoConfig({ platform: p })}
                        className={`py-1.5 text-xs font-medium rounded-md transition-colors ${
                          repoConfig.platform === p
                            ? 'bg-white text-slate-950 shadow-2xs'
                            : 'text-slate-600'
                        }`}
                      >
                        {p === 'github' ? 'GitHub' : 'Gitee (码云)'}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    主分支名称
                  </label>
                  <input
                    type="text"
                    value={repoConfig.baseBranch}
                    onChange={(e) => updateRepoConfig({ baseBranch: e.target.value })}
                    placeholder="main"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    上游仓库拥有者（Owner / Org）
                  </label>
                  <input
                    type="text"
                    value={repoConfig.owner}
                    onChange={(e) => updateRepoConfig({ owner: e.target.value })}
                    placeholder="例如：open-cognition-lab"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    上游仓库名（Repo）
                  </label>
                  <input
                    type="text"
                    value={repoConfig.repo}
                    onChange={(e) => updateRepoConfig({ repo: e.target.value })}
                    placeholder="例如：concept-dag-corpus"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    概念卡片目录
                  </label>
                  <input
                    type="text"
                    value={repoConfig.conceptsDir}
                    onChange={(e) => updateRepoConfig({ conceptsDir: e.target.value })}
                    placeholder="concepts"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    逻辑推理目录
                  </label>
                  <input
                    type="text"
                    value={repoConfig.logicDir}
                    onChange={(e) => updateRepoConfig({ logicDir: e.target.value })}
                    placeholder="logic"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>
              </div>

              {/* OAuth Device Flow Section */}
              <div className="pt-4 border-t border-slate-200 space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <KeyRound className="w-4 h-4 text-slate-600" />
                    <h3 className="text-xs font-semibold text-slate-800">
                      账号授权（OAuth Device Flow 或个人访问令牌）
                    </h3>
                  </div>
                  {repoConfig.username && (
                    <span className="text-xs font-mono text-emerald-700">
                      已授权 @{repoConfig.username}
                    </span>
                  )}
                </div>

                {repoConfig.platform === 'github' && (
                  <div className="rounded-lg border border-slate-200 bg-slate-50/70 p-3.5 space-y-2.5">
                    <div className="flex flex-col sm:flex-row gap-2">
                      <input
                        type="text"
                        value={repoConfig.oauthClientId}
                        onChange={(e) => updateRepoConfig({ oauthClientId: e.target.value })}
                        placeholder="填写已开启 Device Flow 的 GitHub OAuth Client ID"
                        className="flex-1 rounded-md border border-slate-200 bg-white px-3 py-1.5 text-xs font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={handleStartDeviceFlow}
                        className="px-3 py-1.5 text-xs font-medium text-white bg-slate-900 hover:bg-slate-800 rounded-md whitespace-nowrap"
                      >
                        获取 8 位配对码登录
                      </button>
                    </div>

                    {deviceFlow && (
                      <div className="rounded-md border border-blue-200 bg-blue-50 p-3 flex flex-wrap items-center justify-between gap-3">
                        <div>
                          <div className="text-xs text-blue-900">请在浏览器打开授权页并输入配对码：</div>
                          <div className="mt-1 font-mono text-lg font-bold tracking-widest text-blue-950">
                            {deviceFlow.userCode}
                          </div>
                        </div>
                        <a
                          href={deviceFlow.verificationUri}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white bg-blue-700 hover:bg-blue-800 rounded-md"
                        >
                          <span>前往 GitHub 确认</span>
                          <ExternalLink className="w-3.5 h-3.5" />
                        </a>
                      </div>
                    )}

                    {deviceFlowError && (
                      <p className="text-xs text-red-700">{deviceFlowError}</p>
                    )}
                  </div>
                )}

                <div>
                  <label className="block text-xs font-medium text-slate-700 mb-1">
                    Personal Access Token（可选高级入口，仅保存在当前浏览器本地）
                  </label>
                  <input
                    type="password"
                    value={repoConfig.token}
                    onChange={(e) => updateRepoConfig({ token: e.target.value })}
                    placeholder="ghp_... 或 Gitee Private Token"
                    className="w-full rounded-lg border border-slate-200 px-3 py-2 text-sm font-mono text-slate-900 focus:border-blue-600 focus:outline-none"
                  />
                </div>
              </div>

              {/* Remote Snapshot Sync */}
              <div className="pt-4 border-t border-slate-200 flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={handleSyncFromRemote}
                    disabled={syncing || !isRepoConfigured}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium text-slate-900 bg-white border border-slate-300 hover:bg-slate-50 disabled:opacity-50 rounded-lg"
                  >
                    <RefreshCw className={`w-3.5 h-3.5 ${syncing ? 'animate-spin' : ''}`} />
                    <span>{syncing ? '正在拉取远端快照...' : '从远端仓库同步快照'}</span>
                  </button>
                  <button
                    type="button"
                    onClick={resetToSeedCorpus}
                    className="px-3 py-2 text-xs font-medium text-slate-600 hover:text-slate-900 hover:bg-slate-100 rounded-lg"
                  >
                    恢复内置示范语料
                  </button>
                </div>

                {syncMessage && (
                  <p
                    className={`text-xs ${
                      syncMessage.kind === 'ok' ? 'text-emerald-700' : 'text-red-700'
                    }`}
                  >
                    {syncMessage.text}
                  </p>
                )}
              </div>
            </div>
          )}

          {tab === 'history' && (
            <div>
              {contributions.length === 0 ? (
                <div className="py-10 text-center text-sm text-slate-500">
                  尚无提交记录。完成首次「一键提交贡献」后，PR 链接与分支信息会自动记录在此。
                </div>
              ) : (
                <ul className="divide-y divide-slate-200 border border-slate-200 rounded-lg overflow-hidden">
                  {contributions.map((item) => (
                    <li
                      key={item.id}
                      className="p-4 flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs"
                    >
                      <div className="space-y-1">
                        <div className="font-semibold text-sm text-slate-900">{item.title}</div>
                        <div className="text-slate-500 tabular-nums">
                          {item.repoFullName} · 分支 <code className="font-mono">{item.branchName}</code> ·{' '}
                          {new Date(item.timestamp).toLocaleString('zh-CN')}
                        </div>
                      </div>
                      {item.prUrl && (
                        <a
                          href={item.prUrl}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1 text-blue-700 font-medium hover:underline shrink-0"
                        >
                          <span>PR #{item.prNumber || ''}</span>
                          <ExternalLink className="w-3.5 h-3.5" />
                        </a>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
        </div>

        {/* Footer Actions */}
        <div className="px-5 py-3.5 border-t border-slate-200 bg-slate-50 flex flex-wrap items-center justify-between gap-3 shrink-0">
          <button
            type="button"
            onClick={handleExportLocalPatch}
            disabled={draftChanges.length === 0}
            className="inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium text-slate-700 hover:text-slate-950 border border-slate-200 bg-white hover:bg-slate-50 disabled:opacity-40 rounded-lg whitespace-nowrap"
          >
            <Download className="w-3.5 h-3.5" />
            <span>离线导出变更包 (.json)</span>
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="px-3.5 py-2 text-xs font-medium text-slate-600 hover:text-slate-950 rounded-lg"
            >
              关闭
            </button>
            <button
              type="button"
              onClick={handleOneClickSubmit}
              disabled={submitting || !validationReport.canSubmit || draftChanges.length === 0}
              className="inline-flex items-center gap-2 px-4 py-2 text-xs sm:text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 disabled:bg-slate-300 rounded-lg transition-colors whitespace-nowrap"
            >
              {submitting ? (
                <Loader2 className="w-4 h-4 animate-spin" />
              ) : (
                <GitPullRequest className="w-4 h-4" />
              )}
              <span>
                {!isRepoConfigured || !isAuthorized
                  ? '配置仓库并提交 PR'
                  : submitting
                    ? '正在自动提交...'
                    : '确认一键提交 PR'}
              </span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
