import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  GitPullRequest,
  History,
  Info,
  KeyRound,
  Loader2,
  RefreshCw,
  RotateCcw,
  Settings2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import {
  exchangeGiteeOAuthCodeViaBridge,
  getGiteeOAuthAuthorizeUrlViaBridge,
  GITEE_NO_DEVICE_FLOW_NOTICE,
  openExternalUrl,
  pollGithubDeviceTokenViaBridge,
  startGithubDeviceFlowViaBridge,
  submitPrViaBridge,
  syncUpstreamViaBridge,
} from '../../bridge/tauriBridge';
import { computeLineDiff } from '../../engine/diff';
import type { ContributionRecord, GitPlatform, SubmitPipelineStep } from '../../engine/types';
import { useCorpusStore } from '../../store/useCorpusStore';

type ModalTab = 'submit' | 'repo' | 'history';

const STATUS_BADGE_MAP: Record<
  ContributionRecord['status'],
  { label: string; className: string }
> = {
  merged: {
    label: '已合并',
    className: 'bg-[#f0fdf4] text-[#134e4a] border-[#134e4a]/30',
  },
  open: {
    label: '审核中',
    className: 'bg-[#eff6ff] text-[#1b365d] border-[#1b365d]/30',
  },
  submitted: {
    label: '已提交',
    className: 'bg-[#eff6ff] text-[#1b365d] border-[#1b365d]/30',
  },
  closed: {
    label: '已关闭',
    className: 'bg-[#fff1f2] text-[#be123c] border-[#be123c]/30',
  },
  exported_local: {
    label: '本地导出',
    className: 'bg-[#f9f9ff] text-[#44474e] border-[#cbd5e1]',
  },
};

export function SubmitContributionModal() {
  const open = useCorpusStore((s) => s.submitModalOpen);
  const setOpen = useCorpusStore((s) => s.setSubmitModalOpen);
  const draftChanges = useCorpusStore((s) => s.draftChanges);
  const validationReport = useCorpusStore((s) => s.validationReport);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const repoConfig = useCorpusStore((s) => s.repoConfig);
  const contributions = useCorpusStore((s) => s.contributions);
  const lastSyncedAt = useCorpusStore((s) => s.lastSyncedAt);

  const updateRepoConfig = useCorpusStore((s) => s.updateRepoConfig);
  const applySyncedSnapshot = useCorpusStore((s) => s.applySyncedSnapshot);
  const applyTauriWorkspaceState = useCorpusStore((s) => s.applyTauriWorkspaceState);
  const markDraftsCommitted = useCorpusStore((s) => s.markDraftsCommitted);
  const revertAllDrafts = useCorpusStore((s) => s.revertAllDrafts);
  const resetToSeedCorpus = useCorpusStore((s) => s.resetToSeedCorpus);
  const refreshContributionStatuses = useCorpusStore((s) => s.refreshContributionStatuses);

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
  const [syncMessage, setSyncMessage] = useState<{ kind: 'ok' | 'err'; text: string } | null>(
    null
  );

  // History refresh state
  const [refreshingStatuses, setRefreshingStatuses] = useState(false);
  const [historyMessage, setHistoryMessage] = useState('');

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
  const isMountedRef = useRef(true);
  const pollRunIdRef = useRef(0);

  // Gitee OAuth2 Authorization Code state
  const [giteeRedirectUri, setGiteeRedirectUri] = useState('http://127.0.0.1:4321/callback');
  const [giteeAuthCode, setGiteeAuthCode] = useState('');
  const [giteeOAuthBusy, setGiteeOAuthBusy] = useState(false);
  const [giteeOAuthError, setGiteeOAuthError] = useState('');
  const [showAdvancedHosts, setShowAdvancedHosts] = useState(false);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      pollRunIdRef.current += 1;
      if (pollTimerRef.current !== null) {
        window.clearTimeout(pollTimerRef.current);
        pollTimerRef.current = null;
      }
    };
  }, []);

  const hasAuthToken = Boolean(repoConfig.token.trim());
  useEffect(() => {
    if (!open || repoConfig.platform !== 'github' || hasAuthToken) {
      pollRunIdRef.current += 1;
      if (pollTimerRef.current !== null) {
        window.clearTimeout(pollTimerRef.current);
        pollTimerRef.current = null;
      }
    }
  }, [open, repoConfig.platform, hasAuthToken]);

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true;
      setSubmitError('');
      setSubmitSuccess(null);
      if (draftChanges.length > 0) {
        const titles = draftChanges
          .slice(0, 3)
          .map((d) => d.title)
          .join('、');
        setPrTitle(
          `语料贡献：${titles}${draftChanges.length > 3 ? ` 等 ${draftChanges.length} 项更新` : ''}`
        );
      } else {
        setPrTitle('');
      }
    } else if (!open) {
      wasOpenRef.current = false;
    }
  }, [open, draftChanges]);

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
      added.length
        ? `- 新增卡片 (${added.length})：${added.map((c) => `\`${c.title}\``).join('、')}`
        : '',
      modified.length
        ? `- 修改卡片 (${modified.length})：${modified.map((c) => `\`${c.title}\``).join('、')}`
        : '',
      deleted.length
        ? `- 删除卡片 (${deleted.length})：${deleted.map((c) => `\`${c.title}\``).join('、')}`
        : '',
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

  const progressPercent = useMemo(() => {
    if (steps.length === 0) return 0;
    const total = steps.length;
    let score = 0;
    for (const s of steps) {
      if (s.status === 'done') score += 1;
      else if (s.status === 'running') score += 0.5;
    }
    return Math.min(100, Math.round((score / total) * 100));
  }, [steps]);

  if (!open) return null;

  const isRepoConfigured = Boolean(repoConfig.owner.trim() && repoConfig.repo.trim());
  const isAuthorized = Boolean(repoConfig.token.trim());

  const schedulePoll = (deviceCode: string, delayMs: number, runId = pollRunIdRef.current) => {
    if (pollTimerRef.current !== null) {
      window.clearTimeout(pollTimerRef.current);
      pollTimerRef.current = null;
    }
    if (!isMountedRef.current || pollRunIdRef.current !== runId) return;
    pollTimerRef.current = window.setTimeout(async () => {
      pollTimerRef.current = null;
      if (!isMountedRef.current || pollRunIdRef.current !== runId) return;
      try {
        const pollRes = await pollGithubDeviceTokenViaBridge(
          useCorpusStore.getState().repoConfig,
          deviceCode
        );
        if (!isMountedRef.current || pollRunIdRef.current !== runId) return;
        if (pollRes.status === 'authorized') {
          updateRepoConfig({
            token: pollRes.accessToken,
            username: pollRes.username || '',
          });
          setDeviceFlow(null);
          return;
        }
        if (pollRes.status === 'failed') {
          setDeviceFlowError(pollRes.error);
          setDeviceFlow(null);
          return;
        }
        const nextDelay = Math.max(5, pollRes.suggestedIntervalSecs) * 1000;
        schedulePoll(deviceCode, nextDelay, runId);
      } catch {
        if (!isMountedRef.current || pollRunIdRef.current !== runId) return;
        schedulePoll(deviceCode, delayMs, runId);
      }
    }, delayMs);
  };

  const handleStartDeviceFlow = async () => {
    setDeviceFlowError('');
    if (!repoConfig.oauthClientId.trim()) {
      setDeviceFlowError(
        '请先填写 GitHub OAuth App 的 Client ID，或直接使用下方 Personal Access Token。'
      );
      return;
    }

    const runId = ++pollRunIdRef.current;
    try {
      const info = await startGithubDeviceFlowViaBridge(repoConfig);
      if (!isMountedRef.current || pollRunIdRef.current !== runId) return;
      const intervalMs = Math.max(5, info.interval || 5) * 1000;
      setDeviceFlow({
        userCode: info.userCode,
        verificationUri: info.verificationUri || 'https://github.com/login/device',
        deviceCode: info.deviceCode,
        interval: intervalMs,
        polling: true,
      });
      schedulePoll(info.deviceCode, intervalMs, runId);
    } catch (err) {
      if (!isMountedRef.current) return;
      setDeviceFlowError(err instanceof Error ? err.message : '连接授权服务失败，请检查网络。');
    }
  };

  const handleOpenGiteeAuthorize = async () => {
    setGiteeOAuthError('');
    try {
      const stateStr = `wt_${Date.now()}`;
      const authUrl = await getGiteeOAuthAuthorizeUrlViaBridge(
        repoConfig,
        giteeRedirectUri,
        stateStr
      );
      await openExternalUrl(authUrl);
    } catch (err) {
      setGiteeOAuthError(
        err instanceof Error ? err.message : '生成 Gitee OAuth 授权地址失败。'
      );
    }
  };

  const handleExchangeGiteeCode = async () => {
    setGiteeOAuthError('');
    if (!giteeAuthCode.trim()) {
      setGiteeOAuthError('请粘贴浏览器回调地址中的 code 参数值。');
      return;
    }
    setGiteeOAuthBusy(true);
    try {
      const ident = await exchangeGiteeOAuthCodeViaBridge(
        repoConfig,
        giteeAuthCode.trim(),
        giteeRedirectUri.trim()
      );
      updateRepoConfig({
        token: ident.accessToken,
        username: ident.username || '',
      });
      if (!isMountedRef.current) return;
      setGiteeAuthCode('');
    } catch (err) {
      if (!isMountedRef.current) return;
      setGiteeOAuthError(err instanceof Error ? err.message : 'Gitee 授权码换取令牌失败。');
    } finally {
      if (isMountedRef.current) {
        setGiteeOAuthBusy(false);
      }
    }
  };

  const handleSyncFromRemote = async () => {
    setSyncing(true);
    setSyncMessage(null);
    try {
      const res = await syncUpstreamViaBridge(repoConfig, false);
      if (res.mode === 'tauri') {
        applyTauriWorkspaceState(res.result.state);
        if (!isMountedRef.current) return;
        const preservedCount = res.result.preservedDirtyIds.length;
        setSyncMessage({
          kind: 'ok',
          text: `同步成功：更新 ${res.result.updatedConcepts} 张概念、${res.result.updatedLogic} 张逻辑卡${
            preservedCount > 0 ? `（保留 ${preservedCount} 项本地未提交草稿）` : ''
          }。`,
        });
      } else {
        const { preservedDirtyIds } = applySyncedSnapshot(res.concepts, res.logic, false);
        if (!isMountedRef.current) return;
        setSyncMessage({
          kind: 'ok',
          text: `同步成功：拉取 ${res.concepts.length} 张概念、${res.logic.length} 张逻辑卡${
            preservedDirtyIds.length > 0
              ? `（已保留 ${preservedDirtyIds.length} 项本地草稿）`
              : ''
          }。`,
        });
      }
    } catch (err) {
      if (!isMountedRef.current) return;
      setSyncMessage({
        kind: 'err',
        text:
          err instanceof Error
            ? err.message
            : '网络异常，无法连接远端仓库，当前可继续离线编辑。',
      });
    } finally {
      if (isMountedRef.current) {
        setSyncing(false);
      }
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

    const committedChanges = draftChanges;
    const startWorkspace = useCorpusStore.getState().sandboxRootPath;
    try {
      const result = await submitPrViaBridge({
        config: repoConfig,
        prTitle: prTitle.trim() || `语料贡献：更新 ${committedChanges.length} 张卡片`,
        prBody: generatedPrBody,
        changes: committedChanges,
        onProgress: (incomingSteps) => {
          if (isMountedRef.current) {
            setSteps(incomingSteps);
          }
        },
      });

      if (result.mode === 'tauri') {
        const currWorkspace = useCorpusStore.getState().sandboxRootPath;
        if (!startWorkspace || currWorkspace === startWorkspace) {
          applyTauriWorkspaceState(result.state);
        }
        if (!isMountedRef.current) return;
        setSubmitSuccess({
          prUrl: result.record.prUrl,
          prNumber: result.record.prNumber,
          branchName: result.record.branchName,
        });
        setPrTitle('');
      } else {
        if (result.username && result.username !== repoConfig.username) {
          updateRepoConfig({ username: result.username });
        }
        markDraftsCommitted(result.record, committedChanges);
        if (!isMountedRef.current) return;
        setSteps(result.steps);
        setSubmitSuccess({
          prUrl: result.record.prUrl,
          prNumber: result.record.prNumber,
          branchName: result.record.branchName,
        });
        setPrTitle('');
      }
    } catch (err) {
      if (!isMountedRef.current) return;
      setSubmitError(
        err instanceof Error
          ? err.message
          : '提交时网络中断，你的所有本地草稿均安全保留，恢复网络后可随时重试。'
      );
      setSteps((prev) =>
        prev.map((s) => (s.status === 'running' ? { ...s, status: 'error' } : s))
      );
    } finally {
      if (isMountedRef.current) {
        setSubmitting(false);
      }
    }
  };

  const handleRefreshStatuses = async () => {
    setRefreshingStatuses(true);
    setHistoryMessage('');
    try {
      await refreshContributionStatuses();
      if (!isMountedRef.current) return;
      setHistoryMessage('已同步最新 Pull Request 审核状态。');
    } catch (err) {
      if (!isMountedRef.current) return;
      setHistoryMessage(
        err instanceof Error ? err.message : '刷新 PR 状态失败，请检查网络或令牌权限。'
      );
    } finally {
      if (isMountedRef.current) {
        setRefreshingStatuses(false);
      }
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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-[#111c2d]/45 p-2 sm:p-6">
      <div className="w-full max-w-3xl max-h-[92dvh] bg-white rounded-[8px] border border-[#cbd5e1] flex flex-col overflow-hidden">
        {/* Header */}
        <div className="px-4 sm:px-5 py-3.5 border-b border-[#cbd5e1] flex items-center justify-between gap-3 shrink-0">
          <div className="min-w-0">
            <h2 className="font-display text-base sm:text-lg font-bold text-[#111c2d] truncate">
              本地优先同步与一键提交贡献
            </h2>
            <p className="text-xs text-[#44474e] mt-0.5 line-clamp-2">
              通过 GitHub / Gitee REST API 自动完成 Fork、建分支、写入文件与发起 PR。
            </p>
          </div>
          <button
            type="button"
            onClick={() => setOpen(false)}
            aria-label="关闭窗口"
            className="p-1.5 text-[#44474e] hover:text-[#111c2d] hover:bg-[#f9f9ff] rounded-[4px] shrink-0"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Tabs — horizontally scrollable on 390px without clipping */}
        <div className="px-4 border-b border-[#cbd5e1] flex items-center gap-4 sm:gap-6 overflow-x-auto text-sm shrink-0 bg-[#f9f9ff]">
          {(
            [
              { id: 'submit', label: `变更与提交 (${draftChanges.length})`, icon: GitPullRequest },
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
                className={`relative py-2.5 inline-flex items-center gap-1.5 text-xs sm:text-sm font-medium whitespace-nowrap shrink-0 transition-colors ${
                  active ? 'text-[#002046] font-semibold' : 'text-[#44474e] hover:text-[#111c2d]'
                }`}
              >
                <Icon className="w-3.5 h-3.5 sm:w-4 sm:h-4 shrink-0" />
                <span className="tabular-nums">{t.label}</span>
                {active && (
                  <span className="absolute bottom-0 left-0 right-0 h-0.5 bg-[#1b365d]" />
                )}
              </button>
            );
          })}
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-4 sm:p-5 space-y-4">
          {tab === 'submit' && (
            <>
              {/* Validation Gate */}
              {!validationReport.canSubmit ? (
                <div className="rounded-[4px] border border-[#be123c] bg-[#fff1f2] p-3.5 space-y-2">
                  <div className="flex items-center gap-2 text-xs sm:text-sm font-semibold text-[#be123c]">
                    <AlertTriangle className="w-4 h-4 text-[#ba1a1a] shrink-0" />
                    <span>提交已阻止：本地质检发现 {validationReport.errorCount} 处阻断错误</span>
                  </div>
                  <ul className="space-y-1 text-xs text-[#be123c] pl-5 list-disc">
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
                <div className="rounded-[4px] border border-[#134e4a]/40 bg-[#f0fdf4] px-3.5 py-2.5 flex items-center gap-2 text-xs text-[#134e4a]">
                  <CheckCircle2 className="w-4 h-4 shrink-0" />
                  <span>
                    本地 DAG 无环校验与格式检查全部通过（最大深度 L{dagReport.maxDepth}，0 条循环定义）。
                  </span>
                </div>
              )}

              {/* Success Notice */}
              {submitSuccess && (
                <div className="rounded-[4px] border border-[#1b365d]/30 bg-[#eff6ff] p-3.5 space-y-2">
                  <div className="flex items-center gap-2 text-sm font-semibold text-[#002046]">
                    <CheckCircle2 className="w-4 h-4 text-[#1b365d] shrink-0" />
                    <span>Pull Request #{submitSuccess.prNumber} 已自动创建成功！</span>
                  </div>
                  <p className="text-xs text-[#1b365d]">
                    贡献分支：<code className="font-mono">{submitSuccess.branchName}</code>
                  </p>
                  {submitSuccess.prUrl && (
                    <button
                      type="button"
                      onClick={() => openExternalUrl(submitSuccess.prUrl)}
                      className="inline-flex items-center gap-1.5 text-xs font-semibold text-[#002046] hover:underline"
                    >
                      <span>打开 Pull Request 页面查看审核进度</span>
                      <ExternalLink className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              )}

              {submitError && (
                <div className="rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-3.5 py-2.5 text-xs text-[#be123c]">
                  {submitError}
                </div>
              )}

              {/* Pipeline Progress + Numeric Progress Bar */}
              {steps.length > 0 && (
                <div className="rounded-[4px] border border-[#cbd5e1] p-3.5 space-y-2.5 bg-white">
                  <div className="flex items-center justify-between gap-2 text-xs font-semibold text-[#111c2d]">
                    <span>自动化提交流水线进度</span>
                    <span className="font-mono tabular-nums text-[#1b365d]">
                      {progressPercent}%
                    </span>
                  </div>
                  <div className="w-full h-1.5 bg-[#e2e8f0] rounded-full overflow-hidden">
                    <div
                      className="h-full bg-[#1b365d] transition-all duration-300"
                      style={{ width: `${progressPercent}%` }}
                    />
                  </div>
                  <div className="space-y-1.5 pt-1">
                    {steps.map((s) => (
                      <div key={s.key} className="flex items-center justify-between gap-2 text-xs">
                        <div className="flex items-center gap-2 min-w-0">
                          {s.status === 'running' && (
                            <Loader2 className="w-3.5 h-3.5 text-[#1b365d] animate-spin shrink-0" />
                          )}
                          {s.status === 'done' && (
                            <CheckCircle2 className="w-3.5 h-3.5 text-[#134e4a] shrink-0" />
                          )}
                          {s.status === 'error' && (
                            <AlertTriangle className="w-3.5 h-3.5 text-[#be123c] shrink-0" />
                          )}
                          {s.status === 'pending' && (
                            <span className="w-3.5 h-3.5 rounded-full border border-[#cbd5e1] inline-block shrink-0" />
                          )}
                          <span className="text-[#111c2d] truncate">{s.label}</span>
                        </div>
                        {s.detail && (
                          <span className="font-mono text-[11px] text-[#44474e] truncate max-w-[45%]">
                            {s.detail}
                          </span>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Draft Changes List */}
              {draftChanges.length === 0 ? (
                <div className="rounded-[4px] border border-dashed border-[#cbd5e1] py-8 text-center">
                  <p className="text-sm font-medium text-[#111c2d]">当前没有未提交的本地草稿变更</p>
                  <p className="mt-1 text-xs text-[#44474e]">
                    在图谱工作台编辑概念或认领红链后，所有改动会自动汇集到这里。
                  </p>
                </div>
              ) : (
                <div className="space-y-4">
                  <div>
                    <label className="block text-xs font-medium text-[#111c2d] mb-1">
                      本次贡献标题（PR Title）
                    </label>
                    <input
                      type="text"
                      value={prTitle}
                      onChange={(e) => setPrTitle(e.target.value)}
                      className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-2 text-sm text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                    />
                  </div>

                  <div>
                    <div className="flex flex-wrap items-center justify-between gap-2 mb-2">
                      <span className="text-xs font-semibold text-[#111c2d]">
                        变更文件清单（{draftChanges.length} 份）
                      </span>
                      <button
                        type="button"
                        onClick={revertAllDrafts}
                        className="inline-flex items-center gap-1 text-xs text-[#44474e] hover:text-[#be123c]"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>全部撤销草稿</span>
                      </button>
                    </div>

                    <div className="border border-[#cbd5e1] rounded-[4px] divide-y divide-[#e2e8f0] overflow-hidden">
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
                              className="w-full px-3 py-2 flex items-center justify-between gap-2 text-left hover:bg-[#f9f9ff] text-xs"
                            >
                              <div className="flex items-center gap-2 min-w-0">
                                {isExpanded ? (
                                  <ChevronDown className="w-3.5 h-3.5 text-[#44474e] shrink-0" />
                                ) : (
                                  <ChevronRight className="w-3.5 h-3.5 text-[#44474e] shrink-0" />
                                )}
                                <span className="font-medium text-[#111c2d] truncate">
                                  {ch.title}
                                </span>
                                <span className="font-mono text-[#44474e] truncate hidden sm:inline">
                                  {ch.path}
                                </span>
                              </div>
                              <span
                                className={`shrink-0 font-medium ${
                                  ch.action === 'added'
                                    ? 'text-[#134e4a]'
                                    : ch.action === 'deleted'
                                      ? 'text-[#be123c]'
                                      : 'text-[#1b365d]'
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
                              <div className="border-t border-[#e2e8f0] bg-[#f9f9ff] font-mono text-[11px] max-h-52 overflow-y-auto">
                                {lines.map((line, i) => (
                                  <div
                                    key={i}
                                    className={`px-3 py-0.5 whitespace-pre-wrap break-all ${
                                      line.type === 'added'
                                        ? 'bg-[#f0fdf4] text-[#134e4a]'
                                        : line.type === 'removed'
                                          ? 'bg-[#fff1f2] text-[#be123c]'
                                          : 'text-[#44474e]'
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

                  <div>
                    <span className="block text-xs font-semibold text-[#111c2d] mb-1.5">
                      程序自动生成的 PR 校验报告正文
                    </span>
                    <pre className="rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] p-3 font-mono text-xs text-[#44474e] whitespace-pre-wrap leading-relaxed max-h-36 overflow-y-auto">
                      {generatedPrBody}
                    </pre>
                  </div>
                </div>
              )}
            </>
          )}

          {tab === 'repo' && (
            <div className="space-y-5">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    托管平台（零硬编码可切换）
                  </label>
                  <div className="grid grid-cols-2 p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px]">
                    {(['github', 'gitee'] as GitPlatform[]).map((p) => (
                      <button
                        key={p}
                        type="button"
                        onClick={() => updateRepoConfig({ platform: p })}
                        className={`py-1.5 text-xs font-medium rounded-[4px] transition-colors ${
                          repoConfig.platform === p
                            ? 'bg-[#1b365d] text-white'
                            : 'text-[#44474e]'
                        }`}
                      >
                        {p === 'github' ? 'GitHub' : 'Gitee (码云)'}
                      </button>
                    ))}
                  </div>
                </div>

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    主分支名称
                  </label>
                  <input
                    type="text"
                    value={repoConfig.baseBranch}
                    onChange={(e) => updateRepoConfig({ baseBranch: e.target.value })}
                    placeholder="main"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    上游仓库拥有者（Owner / Org）
                  </label>
                  <input
                    type="text"
                    value={repoConfig.owner}
                    onChange={(e) => updateRepoConfig({ owner: e.target.value })}
                    placeholder="例如：simple-calcate"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    上游仓库名（Repo）
                  </label>
                  <input
                    type="text"
                    value={repoConfig.repo}
                    onChange={(e) => updateRepoConfig({ repo: e.target.value })}
                    placeholder="例如：WorldTree"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    概念卡片目录
                  </label>
                  <input
                    type="text"
                    value={repoConfig.conceptsDir}
                    onChange={(e) => updateRepoConfig({ conceptsDir: e.target.value })}
                    placeholder="concepts"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    逻辑推理目录
                  </label>
                  <input
                    type="text"
                    value={repoConfig.logicDir}
                    onChange={(e) => updateRepoConfig({ logicDir: e.target.value })}
                    placeholder="logic"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>
              </div>

              {/* Authorization Section */}
              <div className="pt-4 border-t border-[#e2e8f0] space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <KeyRound className="w-4 h-4 text-[#1b365d]" />
                    <h3 className="text-xs font-semibold text-[#111c2d]">
                      账号授权（OAuth 或个人访问令牌）
                    </h3>
                  </div>
                  {repoConfig.username && (
                    <span className="text-xs font-mono text-[#134e4a] font-medium">
                      已授权 @{repoConfig.username}
                    </span>
                  )}
                </div>

                {repoConfig.platform === 'github' ? (
                  <div className="rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] p-3.5 space-y-2.5">
                    <div className="flex flex-col sm:flex-row gap-2">
                      <input
                        type="text"
                        value={repoConfig.oauthClientId}
                        onChange={(e) => updateRepoConfig({ oauthClientId: e.target.value })}
                        placeholder="填写已开启 Device Flow 的 GitHub OAuth Client ID"
                        className="flex-1 rounded-[4px] border border-[#cbd5e1] bg-white px-3 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={handleStartDeviceFlow}
                        className="px-3 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] whitespace-nowrap"
                      >
                        获取 8 位配对码登录
                      </button>
                    </div>

                    {deviceFlow && (
                      <div className="rounded-[4px] border border-[#1b365d]/30 bg-[#eff6ff] p-3 flex flex-wrap items-center justify-between gap-3">
                        <div>
                          <div className="text-xs text-[#002046]">
                            请在浏览器打开授权页并输入配对码：
                          </div>
                          <div className="mt-1 font-mono text-lg font-bold tracking-widest text-[#002046]">
                            {deviceFlow.userCode}
                          </div>
                        </div>
                        <button
                          type="button"
                          onClick={() => openExternalUrl(deviceFlow.verificationUri)}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px]"
                        >
                          <span>前往 GitHub 确认</span>
                          <ExternalLink className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    )}

                    {deviceFlowError && (
                      <p className="text-xs text-[#be123c]">{deviceFlowError}</p>
                    )}
                  </div>
                ) : (
                  <div className="rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] p-3.5 space-y-3">
                    <div className="flex items-start gap-2 rounded-[4px] border border-[#1b365d]/25 bg-[#eff6ff] px-3 py-2 text-xs text-[#002046]">
                      <Info className="w-4 h-4 text-[#1b365d] shrink-0 mt-0.5" />
                      <span>{GITEE_NO_DEVICE_FLOW_NOTICE}</span>
                    </div>

                    <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                      <input
                        type="text"
                        value={repoConfig.oauthClientId}
                        onChange={(e) => updateRepoConfig({ oauthClientId: e.target.value })}
                        placeholder="Gitee OAuth Client ID"
                        className="rounded-[4px] border border-[#cbd5e1] bg-white px-2.5 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                      <input
                        type="password"
                        value={repoConfig.oauthClientSecret || ''}
                        onChange={(e) => updateRepoConfig({ oauthClientSecret: e.target.value })}
                        placeholder="Gitee OAuth Client Secret"
                        className="rounded-[4px] border border-[#cbd5e1] bg-white px-2.5 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                    </div>

                    <div className="flex flex-col sm:flex-row gap-2">
                      <input
                        type="text"
                        value={giteeRedirectUri}
                        onChange={(e) => setGiteeRedirectUri(e.target.value)}
                        placeholder="回调地址 (Redirect URI)"
                        className="flex-1 rounded-[4px] border border-[#cbd5e1] bg-white px-2.5 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={handleOpenGiteeAuthorize}
                        className="inline-flex items-center justify-center gap-1 px-3 py-1.5 text-xs font-medium text-white bg-[#1b365d] hover:bg-[#002046] rounded-[4px] whitespace-nowrap"
                      >
                        <span>打开 Gitee 授权页</span>
                        <ExternalLink className="w-3.5 h-3.5" />
                      </button>
                    </div>

                    <div className="flex flex-col sm:flex-row gap-2">
                      <input
                        type="text"
                        value={giteeAuthCode}
                        onChange={(e) => setGiteeAuthCode(e.target.value)}
                        placeholder="粘贴浏览器回调返回的授权码 (code)"
                        className="flex-1 rounded-[4px] border border-[#cbd5e1] bg-white px-2.5 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                      />
                      <button
                        type="button"
                        disabled={giteeOAuthBusy}
                        onClick={handleExchangeGiteeCode}
                        className="px-3 py-1.5 text-xs font-medium text-[#002046] bg-[#eff6ff] border border-[#1b365d]/30 hover:bg-[#1b365d] hover:text-white disabled:opacity-50 rounded-[4px] whitespace-nowrap"
                      >
                        {giteeOAuthBusy ? '换取中...' : '换取授权令牌'}
                      </button>
                    </div>

                    {giteeOAuthError && (
                      <p className="text-xs text-[#be123c]">{giteeOAuthError}</p>
                    )}
                  </div>
                )}

                <div>
                  <label className="block text-xs font-medium text-[#111c2d] mb-1">
                    Personal Access Token（可选高级入口，本地安全存储）
                  </label>
                  <input
                    type="password"
                    value={repoConfig.token}
                    onChange={(e) => updateRepoConfig({ token: e.target.value })}
                    placeholder="ghp_... 或 Gitee Private Token"
                    className="w-full rounded-[4px] border border-[#cbd5e1] px-3 py-1.5 text-sm font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
                  />
                </div>

                <div>
                  <button
                    type="button"
                    onClick={() => setShowAdvancedHosts((v) => !v)}
                    className="text-xs text-[#44474e] hover:text-[#1b365d] underline"
                  >
                    {showAdvancedHosts
                      ? '收起自定义 API / OAuth 端点配置'
                      : '高级：自定义 API / OAuth 服务地址'}
                  </button>
                  {showAdvancedHosts && (
                    <div className="mt-2 grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                      <input
                        type="text"
                        value={repoConfig.apiBaseUrl || ''}
                        onChange={(e) => updateRepoConfig({ apiBaseUrl: e.target.value })}
                        placeholder="API Base URL（留空使用官方默认）"
                        className="rounded-[4px] border border-[#cbd5e1] px-2.5 py-1.5 text-xs font-mono text-[#111c2d]"
                      />
                      <input
                        type="text"
                        value={repoConfig.oauthBaseUrl || ''}
                        onChange={(e) => updateRepoConfig({ oauthBaseUrl: e.target.value })}
                        placeholder="OAuth Base URL（留空使用官方默认）"
                        className="rounded-[4px] border border-[#cbd5e1] px-2.5 py-1.5 text-xs font-mono text-[#111c2d]"
                      />
                    </div>
                  )}
                </div>
              </div>

              {/* Remote Snapshot Sync */}
              <div className="pt-4 border-t border-[#e2e8f0] space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onClick={handleSyncFromRemote}
                      disabled={syncing || !isRepoConfigured}
                      className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#111c2d] bg-white border border-[#cbd5e1] hover:bg-[#f9f9ff] disabled:opacity-50 rounded-[4px] whitespace-nowrap"
                    >
                      <RefreshCw className={`w-3.5 h-3.5 ${syncing ? 'animate-spin' : ''}`} />
                      <span>{syncing ? '正在拉取快照...' : '从远端仓库同步快照'}</span>
                    </button>
                    <button
                      type="button"
                      onClick={resetToSeedCorpus}
                      className="px-3 py-1.5 text-xs font-medium text-[#44474e] hover:text-[#111c2d] border border-[#cbd5e1] hover:bg-[#f9f9ff] rounded-[4px] whitespace-nowrap"
                    >
                      恢复内置示范语料
                    </button>
                  </div>
                  {lastSyncedAt && (
                    <span className="text-[11px] font-mono text-[#44474e]">
                      上次同步：{new Date(lastSyncedAt).toLocaleString('zh-CN')}
                    </span>
                  )}
                </div>

                {syncMessage && (
                  <p
                    className={`text-xs ${
                      syncMessage.kind === 'ok' ? 'text-[#134e4a]' : 'text-[#be123c]'
                    }`}
                  >
                    {syncMessage.text}
                  </p>
                )}
              </div>
            </div>
          )}

          {tab === 'history' && (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-xs text-[#44474e]">
                  共记录 {contributions.length} 次贡献提交
                </span>
                {contributions.some((c) => Boolean(c.prNumber)) && (
                  <button
                    type="button"
                    disabled={refreshingStatuses}
                    onClick={handleRefreshStatuses}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#1b365d] bg-[#eff6ff] border border-[#1b365d]/30 hover:bg-[#1b365d] hover:text-white disabled:opacity-50 rounded-[4px] whitespace-nowrap"
                  >
                    <RefreshCw
                      className={`w-3.5 h-3.5 ${refreshingStatuses ? 'animate-spin' : ''}`}
                    />
                    <span>{refreshingStatuses ? '刷新中...' : '刷新审核状态'}</span>
                  </button>
                )}
              </div>

              {historyMessage && (
                <p className="text-xs text-[#1b365d] bg-[#eff6ff] border border-[#1b365d]/25 rounded-[4px] px-3 py-1.5">
                  {historyMessage}
                </p>
              )}

              {contributions.length === 0 ? (
                <div className="py-10 text-center text-sm text-[#44474e]">
                  尚无提交记录。完成首次「一键提交贡献」后，PR 链接与分支信息会自动记录在此。
                </div>
              ) : (
                <ul className="divide-y divide-[#e2e8f0] border border-[#cbd5e1] rounded-[4px] overflow-hidden">
                  {contributions.map((item) => {
                    const badge =
                      STATUS_BADGE_MAP[item.status] || STATUS_BADGE_MAP.submitted;
                    return (
                      <li
                        key={item.id}
                        className="p-3.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs"
                      >
                        <div className="space-y-1 min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span
                              className={`px-1.5 py-0.5 rounded-[4px] border font-mono text-[10px] font-semibold ${badge.className}`}
                            >
                              {badge.label}
                            </span>
                            <span className="font-semibold text-sm text-[#111c2d] truncate">
                              {item.title}
                            </span>
                          </div>
                          <div className="text-[#44474e] tabular-nums break-all">
                            {item.repoFullName} · 分支{' '}
                            <code className="font-mono">{item.branchName}</code> ·{' '}
                            {new Date(item.timestamp).toLocaleString('zh-CN')}
                          </div>
                        </div>
                        {item.prUrl && (
                          <button
                            type="button"
                            onClick={() => openExternalUrl(item.prUrl)}
                            className="inline-flex items-center gap-1 text-[#1b365d] font-medium hover:underline shrink-0"
                          >
                            <span>PR #{item.prNumber || ''}</span>
                            <ExternalLink className="w-3.5 h-3.5" />
                          </button>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          )}
        </div>

        {/* Footer Actions */}
        <div className="px-4 sm:px-5 py-3 border-t border-[#cbd5e1] bg-[#f9f9ff] flex flex-wrap items-center justify-between gap-2.5 shrink-0">
          <button
            type="button"
            onClick={handleExportLocalPatch}
            disabled={draftChanges.length === 0}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] bg-white hover:bg-[#eff6ff] disabled:opacity-40 rounded-[4px] whitespace-nowrap"
          >
            <Download className="w-3.5 h-3.5" />
            <span>离线导出变更包 (.json)</span>
          </button>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="px-3 py-1.5 text-xs font-medium text-[#44474e] hover:text-[#111c2d] rounded-[4px]"
            >
              关闭
            </button>
            <button
              type="button"
              onClick={handleOneClickSubmit}
              disabled={submitting || !validationReport.canSubmit || draftChanges.length === 0}
              className="inline-flex items-center gap-1.5 px-4 py-1.5 text-xs sm:text-sm font-medium text-white bg-[#1b365d] hover:bg-[#002046] disabled:bg-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap"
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
