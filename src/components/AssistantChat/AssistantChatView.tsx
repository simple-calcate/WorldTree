import {
  AlertCircle,
  BookmarkPlus,
  Check,
  ChevronDown,
  ChevronUp,
  Copy,
  Loader2,
  RotateCcw,
  Send,
  Settings2,
  Trash2,
} from 'lucide-react';
import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  getDebugServerUrl,
  resolveAiEndpoint,
  setDebugServerUrl,
} from '../../api/aiFieldAssist';
import { isTauriRuntime } from '../../bridge/tauriBridge';
import type { DialogueBranch, DialogueType } from '../../engine/types';
import {
  useCorpusStore,
  type ChatModelId,
  type ChatRoleId,
} from '../../store/useCorpusStore';

const CHAT_ROLES: Array<{
  id: ChatRoleId;
  label: string;
  desc: string;
  dialogueType: DialogueType;
}> = [
  {
    id: 'boundary_probe',
    label: '边界压测官',
    desc: '构造极端案例与临界反例，检验概念适用边界',
    dialogueType: 'boundary_probe',
  },
  {
    id: 'recursive_unpacking',
    label: '递归拆解师',
    desc: '顺着 [[依赖词]] 向下拆解底层机制与观测锚点',
    dialogueType: 'recursive_unpacking',
  },
  {
    id: 'disambiguation',
    label: '近义切割专家',
    desc: '精确辨析易混淆近义词的操作性差异',
    dialogueType: 'disambiguation',
  },
  {
    id: 'de_labeling',
    label: '去标签化分析员',
    desc: '剥离宏大标签与空洞黑话，还原底层机制',
    dialogueType: 'de_labeling',
  },
  {
    id: 'logic_review',
    label: '逻辑与公理助教',
    desc: '按库内定义做显式分步推导，排查循环定义谬误',
    dialogueType: 'boundary_probe',
  },
];

export function AssistantChatView() {
  const concepts = useCorpusStore((s) => s.concepts);
  const dagReport = useCorpusStore((s) => s.dagReport);
  const chatMessages = useCorpusStore((s) => s.chatMessages);
  const chatRoleId = useCorpusStore((s) => s.chatRoleId);
  const chatModel = useCorpusStore((s) => s.chatModel);
  const chatConceptId = useCorpusStore((s) => s.chatConceptId);

  const setChatRoleId = useCorpusStore((s) => s.setChatRoleId);
  const setChatModel = useCorpusStore((s) => s.setChatModel);
  const setChatConceptId = useCorpusStore((s) => s.setChatConceptId);
  const appendChatMessage = useCorpusStore((s) => s.appendChatMessage);
  const updateLastAssistantMessage = useCorpusStore((s) => s.updateLastAssistantMessage);
  const clearChatMessages = useCorpusStore((s) => s.clearChatMessages);
  const updateConcept = useCorpusStore((s) => s.updateConcept);
  const selectNode = useCorpusStore((s) => s.selectNode);
  const setActiveTab = useCorpusStore((s) => s.setActiveTab);

  const [input, setInput] = useState('');
  const [streaming, setStreaming] = useState(false);
  const [errorMsg, setErrorMsg] = useState('');
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [savedNotice, setSavedNotice] = useState('');
  const [mobileConfigOpen, setMobileConfigOpen] = useState(false);
  const [debugUrl, setDebugUrl] = useState(() => getDebugServerUrl());

  const scrollEndRef = useRef<HTMLDivElement | null>(null);
  const isMountedRef = useRef(true);
  const abortControllerRef = useRef<AbortController | null>(null);
  const copyTimerRef = useRef<number | null>(null);
  const inTauri = isTauriRuntime();

  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
      abortControllerRef.current?.abort();
      abortControllerRef.current = null;
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
    };
  }, []);

  const boundConcept = useMemo(
    () => (chatConceptId ? concepts.find((c) => c.id === chatConceptId) || null : null),
    [concepts, chatConceptId]
  );

  const activeRole = useMemo(
    () => CHAT_ROLES.find((r) => r.id === chatRoleId) || CHAT_ROLES[0],
    [chatRoleId]
  );

  useEffect(() => {
    scrollEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [chatMessages, streaming]);

  const starterPrompts = useMemo(() => {
    const title = boundConcept?.title;
    if (!title) {
      return [
        '请检查「知识」「经验」「稳定」三个概念之间是否存在潜在循环依赖或定义重叠。',
        '帮我用无默认比喻的操作性语言起草红链词条「行动」的直白定义与 2 条反例。',
        '请构造一道基于「环境」「稳定」「利用」的公理组合推导题，含显式分步推导。',
      ];
    }
    switch (chatRoleId) {
      case 'boundary_probe':
        return [
          `请针对「${title}」构造 2 个最容易误判的临界反例，并说明各自违背了定义中的哪一项条件。`,
          `如果外部环境发生剧烈变化，「${title}」的适用边界会如何失效？`,
        ];
      case 'recursive_unpacking':
        return [
          `顺着「${title}」定义中的依赖词继续向下拆解，哪些词条还适合继续拆分，哪些应当设为观测锚点？`,
          `如何为「${title}」设计一条可重复检验的操作性观测判据？`,
        ];
      case 'disambiguation':
        return [
          `「${title}」最容易和哪两个日常近义词混淆？请按操作性边界逐一精确切割。`,
        ];
      case 'de_labeling':
        return [
          `剥离所有修辞比喻与价值评判后，「${title}」在机制层面上到底包含哪些可观测要素？`,
        ];
      default:
        return [
          `请基于当前「${title}」的定义出一道公理组合推导题，并给出「前提 → 分步推导 → 结论」。`,
        ];
    }
  }, [boundConcept?.title, chatRoleId]);

  const sendMessage = async (textOverride?: string) => {
    const content = (textOverride ?? input).trim();
    if (!content || streaming) return;

    setErrorMsg('');
    setSavedNotice('');

    let endpoint: string;
    try {
      endpoint = resolveAiEndpoint('/api/chat');
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : '当前为离线沙盒模式，未配置调试服务端地址。');
      return;
    }

    setInput('');

    const historyPayload = chatMessages
      .filter((m) => m.text.trim().length > 0)
      .map((m) => ({
        role: m.role === 'assistant' ? ('model' as const) : ('user' as const),
        text: m.text,
      }));

    appendChatMessage({
      id: `u_${Date.now()}`,
      role: 'user',
      text: content,
    });
    appendChatMessage({
      id: `a_${Date.now() + 1}`,
      role: 'assistant',
      text: '',
    });

    setStreaming(true);

    const conceptContext = boundConcept
      ? {
          title: boundConcept.title,
          status: boundConcept.status,
          depth: dagReport.nodes[boundConcept.id]?.depth ?? 0,
          definition: boundConcept.definition,
          anchorCriterion: boundConcept.anchorCriterion,
          examplesSummary: boundConcept.examples
            .filter((e) => e.content.trim())
            .map(
              (e) =>
                `- [${e.kind === 'positive' ? '正例' : '反例'}] ${e.content}${
                  e.reason ? `（原因：${e.reason}）` : ''
                }`
            )
            .join('\n'),
        }
      : null;

    abortControllerRef.current?.abort();
    const controller = new AbortController();
    abortControllerRef.current = controller;

    try {
      const response = await fetch(endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        signal: controller.signal,
        body: JSON.stringify({
          message: content,
          history: historyPayload,
          roleId: chatRoleId,
          model: chatModel,
          conceptContext,
        }),
      });

      if (controller.signal.aborted || !isMountedRef.current) return;

      if (!response.ok) {
        const errData = (await response.json().catch(() => ({}))) as { error?: string };
        if (controller.signal.aborted || !isMountedRef.current) return;
        const msg = errData.error || `请求失败（状态码 ${response.status}）`;
        setErrorMsg(msg);
        updateLastAssistantMessage('');
        setStreaming(false);
        return;
      }

      const reader = response.body?.getReader();
      if (!reader) {
        setErrorMsg('当前运行环境不支持流式读取响应，请刷新后重试。');
        setStreaming(false);
        return;
      }

      const decoder = new TextDecoder('utf-8');
      let buffer = '';
      let accumulated = '';

      while (true) {
        const { value, done } = await reader.read();
        if (controller.signal.aborted || !isMountedRef.current) {
          void reader.cancel().catch(() => {});
          break;
        }
        if (done) break;
        buffer += decoder.decode(value, { stream: true });

        const events = buffer.split('\n\n');
        buffer = events.pop() || '';

        for (const evt of events) {
          const line = evt.trim();
          if (!line.startsWith('data:')) continue;
          const jsonStr = line.slice(5).trim();
          if (!jsonStr) continue;
          try {
            const parsed = JSON.parse(jsonStr) as {
              delta?: string;
              done?: boolean;
              error?: string;
            };
            if (parsed.error) {
              setErrorMsg(parsed.error);
            } else if (parsed.delta) {
              accumulated += parsed.delta;
              updateLastAssistantMessage(accumulated);
            }
          } catch {
            // Ignore partial chunk JSON parse
          }
        }
      }
    } catch {
      if (controller.signal.aborted || !isMountedRef.current) return;
      setErrorMsg('无法连接 AI 调试服务，请确认服务已启动或继续离线编辑语料卡片。');
    } finally {
      if (abortControllerRef.current === controller) {
        abortControllerRef.current = null;
      }
      if (isMountedRef.current) {
        setStreaming(false);
      }
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      sendMessage();
    }
  };

  const handleCopy = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      if (!isMountedRef.current) return;
      setCopiedId(id);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        if (isMountedRef.current) setCopiedId(null);
      }, 1500);
    } catch {
      // Ignore clipboard failure
    }
  };

  const completedTurns = chatMessages.filter((m) => m.text.trim().length > 0);
  const canSaveToConcept = Boolean(boundConcept && completedTurns.length >= 2 && !streaming);

  const handleSaveAsDialogueBranch = () => {
    if (!boundConcept || !canSaveToConcept) return;
    const firstUserMsg = completedTurns.find((m) => m.role === 'user')?.text || '多轮追问记录';
    const branchTitle =
      firstUserMsg.length > 20 ? `${firstUserMsg.slice(0, 20)}…` : firstUserMsg;

    const newBranch: DialogueBranch = {
      id: `br_ai_${Date.now()}`,
      title: `${activeRole.label}：${branchTitle}`,
      type: activeRole.dialogueType,
      turns: completedTurns.map((m, idx) => ({
        id: `t_ai_${Date.now()}_${idx}`,
        role: m.role,
        content: m.text.trim(),
      })),
    };

    updateConcept(boundConcept.id, {
      ...boundConcept,
      dialogues: [...boundConcept.dialogues, newBranch],
    });
    setSavedNotice(`已写入概念「${boundConcept.title}」的追问与推演分支`);
  };

  return (
    <div className="flex-1 min-h-0 flex flex-col lg:flex-row overflow-hidden bg-[#f9f9ff]">
      {/* Mobile Compact Role & Concept Bar */}
      <div className="lg:hidden shrink-0 bg-white border-b border-[#cbd5e1] px-3 py-2 flex items-center justify-between gap-2">
        <div className="min-w-0 flex items-center gap-2">
          <span className="px-1.5 py-0.5 rounded-[4px] bg-[#eff6ff] text-[#1b365d] font-mono text-[11px] font-semibold shrink-0">
            {activeRole.label}
          </span>
          <span className="text-xs text-[#44474e] truncate">
            {boundConcept ? boundConcept.title : '全库通识'}
          </span>
        </div>
        <button
          type="button"
          onClick={() => setMobileConfigOpen((v) => !v)}
          className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#111c2d] border border-[#cbd5e1] rounded-[4px] shrink-0"
        >
          <Settings2 className="w-3.5 h-3.5 text-[#1b365d]" />
          <span>配置</span>
          {mobileConfigOpen ? (
            <ChevronUp className="w-3.5 h-3.5" />
          ) : (
            <ChevronDown className="w-3.5 h-3.5" />
          )}
        </button>
      </div>

      {/* Left Context & Role Configuration Rail */}
      <aside
        className={`${
          mobileConfigOpen ? 'flex max-h-72' : 'hidden'
        } lg:flex w-full lg:w-80 xl:w-88 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-[#cbd5e1] flex-col overflow-y-auto lg:max-h-none`}
      >
        <div className="p-4 sm:p-5 space-y-4">
          <div className="hidden lg:block">
            <h1 className="font-display text-base font-bold text-[#111c2d]">
              多轮追问与推演助手
            </h1>
            <p className="mt-1 text-xs text-[#44474e] leading-relaxed">
              结合当前语料库概念定义展开多轮追问，对话结果可直接沉淀为概念卡片的「追问与推演」训练语料。
            </p>
          </div>

          {/* Concept Context Selector */}
          <div>
            <label className="block text-xs font-semibold text-[#111c2d] mb-1.5">
              绑定库内概念上下文
            </label>
            <select
              value={chatConceptId}
              onChange={(e) => {
                setChatConceptId(e.target.value);
                setSavedNotice('');
              }}
              className="w-full rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] px-3 py-2 text-xs text-[#111c2d] focus:bg-white focus:border-[#1b365d] focus:outline-none"
            >
              <option value="">不绑定特定概念（全库通识辅助）</option>
              {concepts.map((c) => {
                const depth = dagReport.nodes[c.id]?.depth ?? 0;
                return (
                  <option key={c.id} value={c.id}>
                    {c.title}（L{depth} · {c.status === 'anchor' ? '观测锚点' : '活跃概念'}）
                  </option>
                );
              })}
            </select>
            {boundConcept && (
              <p className="mt-2 text-xs text-[#44474e] bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px] p-2.5 leading-relaxed">
                <span className="font-medium text-[#111c2d]">当前定义：</span>
                {boundConcept.definition || '（待填写）'}
              </p>
            )}
          </div>

          {/* Role / System Instruction Selector */}
          <div>
            <label className="block text-xs font-semibold text-[#111c2d] mb-1.5">
              对话角色（System Instruction）
            </label>
            <div className="space-y-1.5">
              {CHAT_ROLES.map((role) => {
                const selected = chatRoleId === role.id;
                return (
                  <button
                    key={role.id}
                    type="button"
                    onClick={() => {
                      setChatRoleId(role.id);
                      setMobileConfigOpen(false);
                    }}
                    className={`w-full text-left px-3 py-2 rounded-[4px] border transition-colors ${
                      selected
                        ? 'border-[#1b365d] bg-[#eff6ff] text-[#002046]'
                        : 'border-[#cbd5e1] bg-white hover:bg-[#f9f9ff] text-[#111c2d]'
                    }`}
                  >
                    <div className="text-xs font-semibold">{role.label}</div>
                    <div className="mt-0.5 text-[11px] text-[#44474e] leading-snug">
                      {role.desc}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Model Selector */}
          <div>
            <label className="block text-xs font-semibold text-[#111c2d] mb-1.5">
              推理模型模式
            </label>
            <div className="grid grid-cols-2 p-0.5 bg-[#f9f9ff] border border-[#cbd5e1] rounded-[4px]">
              {(
                [
                  { id: 'gemini-4-hydrogen', label: '标准推演' },
                  { id: 'gemini-3.1-flash-lite', label: '极速响应' },
                ] as Array<{ id: ChatModelId; label: string }>
              ).map((m) => (
                <button
                  key={m.id}
                  type="button"
                  onClick={() => setChatModel(m.id)}
                  className={`py-1.5 text-xs font-medium rounded-[4px] transition-colors whitespace-nowrap ${
                    chatModel === m.id
                      ? 'bg-[#1b365d] text-white'
                      : 'text-[#44474e] hover:text-[#111c2d]'
                  }`}
                >
                  {m.label}
                </button>
              ))}
            </div>
            <p className="mt-1 text-[11px] font-mono text-[#44474e]">{chatModel}</p>
          </div>

          {/* Optional Debug Server URL (for Tauri offline / Android debugging) */}
          <div className="pt-2 border-t border-[#e2e8f0]">
            <label className="block text-xs font-semibold text-[#111c2d] mb-1">
              AI 调试服务端地址（可选）
            </label>
            <input
              type="text"
              value={debugUrl}
              onChange={(e) => {
                setDebugUrl(e.target.value);
                setDebugServerUrl(e.target.value);
              }}
              placeholder={inTauri ? '例如 http://127.0.0.1:3000' : '留空使用当前同源 /api 服务'}
              className="w-full rounded-[4px] border border-[#cbd5e1] px-2.5 py-1.5 text-xs font-mono text-[#111c2d] focus:border-[#1b365d] focus:outline-none"
            />
          </div>
        </div>
      </aside>

      {/* Right Scrollable Multi-turn Chat Workspace */}
      <main className="flex-1 min-h-0 flex flex-col bg-white overflow-hidden">
        {/* Thread Top Strip */}
        <div className="px-3.5 sm:px-6 py-2.5 border-b border-[#cbd5e1] flex flex-wrap items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-2 text-xs text-[#44474e] min-w-0">
            <span className="font-semibold text-[#111c2d] whitespace-nowrap">
              {activeRole.label}
            </span>
            <span aria-hidden="true">·</span>
            <span className="truncate">
              {boundConcept ? `主题：${boundConcept.title}` : '全库通识模式'}
            </span>
            <span aria-hidden="true">·</span>
            <span className="font-mono tabular-nums whitespace-nowrap">
              {Math.floor(completedTurns.length / 2)} 轮
            </span>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            {canSaveToConcept && (
              <button
                type="button"
                onClick={handleSaveAsDialogueBranch}
                className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#002046] bg-[#eff6ff] hover:bg-[#1b365d] hover:text-white border border-[#1b365d]/30 rounded-[4px] transition-colors whitespace-nowrap"
              >
                <BookmarkPlus className="w-3.5 h-3.5" />
                <span>写入「{boundConcept?.title}」分支</span>
              </button>
            )}
            {chatMessages.length > 0 && (
              <button
                type="button"
                onClick={() => {
                  clearChatMessages();
                  setErrorMsg('');
                  setSavedNotice('');
                }}
                disabled={streaming}
                className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium text-[#44474e] hover:text-[#be123c] hover:bg-[#fff1f2] disabled:opacity-40 rounded-[4px] transition-colors whitespace-nowrap"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>清空</span>
              </button>
            )}
          </div>
        </div>

        {/* Tauri offline hint if unconfigured */}
        {inTauri && !debugUrl.trim() && (
          <div className="px-4 py-2 bg-[#eff6ff] border-b border-[#1b365d]/20 text-xs text-[#002046] shrink-0">
            当前为本地离线沙盒模式：核心图谱、编辑、防环校验、JSONL 导出与 Git PR 提交均离线/直连可用；若需启用 AI 对话，可在配置栏填写本地 Express 调试服务地址。
          </div>
        )}

        {/* Saved Feedback */}
        {savedNotice && (
          <div className="px-4 sm:px-6 py-2 bg-[#f0fdf4] border-b border-[#134e4a]/30 flex flex-wrap items-center justify-between gap-2 text-xs text-[#134e4a] shrink-0">
            <span>{savedNotice}</span>
            {boundConcept && (
              <button
                type="button"
                onClick={() => {
                  selectNode(boundConcept.id, true);
                  setActiveTab('graph');
                }}
                className="font-semibold text-[#134e4a] hover:underline whitespace-nowrap"
              >
                前往卡片编辑器查看
              </button>
            )}
          </div>
        )}

        {/* Scrollable Message Thread */}
        <div className="flex-1 overflow-y-auto px-3.5 sm:px-6 py-4">
          {chatMessages.length === 0 ? (
            <div className="max-w-2xl mx-auto py-4 sm:py-10 space-y-5">
              <div>
                <h2 className="font-display text-lg font-bold text-[#111c2d]">
                  开始围绕概念展开严谨追问
                </h2>
                <p className="mt-1 text-xs sm:text-sm text-[#44474e] leading-relaxed">
                  当前角色为「{activeRole.label}」：{activeRole.desc}。你可以直接输入问题，或点击下方示范追问发起第一轮对话。
                </p>
              </div>

              <div className="space-y-2">
                <div className="text-xs font-semibold text-[#44474e]">建议开场追问</div>
                {starterPrompts.map((prompt, idx) => (
                  <button
                    key={idx}
                    type="button"
                    onClick={() => sendMessage(prompt)}
                    className="w-full text-left px-3.5 py-2.5 rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] hover:bg-[#eff6ff] hover:border-[#1b365d] text-xs sm:text-sm text-[#111c2d] transition-colors leading-relaxed"
                  >
                    {prompt}
                  </button>
                ))}
              </div>
            </div>
          ) : (
            <div className="max-w-3xl mx-auto space-y-4">
              {chatMessages.map((msg, idx) => {
                const isUser = msg.role === 'user';
                const isLastEmptyAssistant =
                  !isUser && idx === chatMessages.length - 1 && !msg.text && streaming;

                return (
                  <div
                    key={msg.id}
                    className={`flex flex-col ${isUser ? 'items-end' : 'items-start'}`}
                  >
                    <div className="mb-1 flex items-center gap-2 text-[11px] text-[#44474e]">
                      <span className="font-medium">
                        {isUser ? '协作者 (U)' : `${activeRole.label} (A)`}
                      </span>
                      {!isUser && msg.text && (
                        <button
                          type="button"
                          onClick={() => handleCopy(msg.id, msg.text)}
                          className="inline-flex items-center gap-1 text-[#44474e] hover:text-[#111c2d]"
                        >
                          {copiedId === msg.id ? (
                            <>
                              <Check className="w-3 h-3 text-[#134e4a]" />
                              <span>已复制</span>
                            </>
                          ) : (
                            <>
                              <Copy className="w-3 h-3" />
                              <span>复制</span>
                            </>
                          )}
                        </button>
                      )}
                    </div>

                    <div
                      className={`max-w-[92%] sm:max-w-[82%] rounded-[4px] px-3.5 py-2.5 text-sm leading-relaxed whitespace-pre-wrap break-words ${
                        isUser
                          ? 'bg-[#1b365d] text-white'
                          : 'bg-[#f9f9ff] border border-[#cbd5e1] text-[#111c2d]'
                      }`}
                    >
                      {isLastEmptyAssistant ? (
                        <span className="inline-flex items-center gap-2 text-xs text-[#44474e]">
                          <Loader2 className="w-3.5 h-3.5 animate-spin text-[#1b365d]" />
                          <span>正在推演回复...</span>
                        </span>
                      ) : (
                        msg.text || (isUser ? '' : '（未返回内容）')
                      )}
                    </div>
                  </div>
                );
              })}

              {errorMsg && (
                <div className="rounded-[4px] border border-[#be123c] bg-[#fff1f2] px-3.5 py-2.5 flex items-start gap-2 text-xs text-[#be123c]">
                  <AlertCircle className="w-4 h-4 text-[#ba1a1a] shrink-0 mt-0.5" />
                  <div className="space-y-1">
                    <p className="font-medium">{errorMsg}</p>
                    <button
                      type="button"
                      onClick={() => {
                        const lastUser = [...chatMessages]
                          .reverse()
                          .find((m) => m.role === 'user');
                        if (lastUser) sendMessage(lastUser.text);
                      }}
                      className="inline-flex items-center gap-1 text-[#be123c] hover:underline font-medium"
                    >
                      <RotateCcw className="w-3 h-3" />
                      <span>重试上一条提问</span>
                    </button>
                  </div>
                </div>
              )}

              <div ref={scrollEndRef} />
            </div>
          )}
        </div>

        {/* Composer */}
        <div className="p-3 sm:px-6 sm:py-3.5 border-t border-[#cbd5e1] bg-white shrink-0">
          <div className="max-w-3xl mx-auto flex items-end gap-2">
            <textarea
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={handleKeyDown}
              rows={2}
              placeholder="输入追问内容、边界反例或待拆解概念（Enter 发送，Shift+Enter 换行）..."
              className="flex-1 rounded-[4px] border border-[#cbd5e1] bg-[#f9f9ff] px-3 py-2 text-sm text-[#111c2d] placeholder:text-[#44474e]/70 focus:bg-white focus:border-[#1b365d] focus:outline-none resize-none leading-relaxed"
            />
            <button
              type="button"
              onClick={() => sendMessage()}
              disabled={!input.trim() || streaming}
              className="h-10 px-3.5 sm:px-4 inline-flex items-center justify-center gap-1.5 text-sm font-medium text-white bg-[#1b365d] hover:bg-[#002046] disabled:bg-[#cbd5e1] rounded-[4px] transition-colors whitespace-nowrap shrink-0"
            >
              {streaming ? (
                <Loader2 className="w-4 h-4 animate-spin" />
              ) : (
                <Send className="w-4 h-4" />
              )}
              <span>发送</span>
            </button>
          </div>
        </div>
      </main>
    </div>
  );
}
