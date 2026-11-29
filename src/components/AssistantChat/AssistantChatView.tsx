import {
  AlertCircle,
  BookmarkPlus,
  Check,
  Copy,
  Loader2,
  RotateCcw,
  Send,
  Trash2,
} from 'lucide-react';
import React, { useEffect, useMemo, useRef, useState } from 'react';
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

  const scrollEndRef = useRef<HTMLDivElement | null>(null);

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
    setInput('');

    // Build history from existing non-empty turns before adding the new turn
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

    try {
      const response = await fetch('/api/chat', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          message: content,
          history: historyPayload,
          roleId: chatRoleId,
          model: chatModel,
          conceptContext,
        }),
      });

      if (!response.ok) {
        const errData = (await response.json().catch(() => ({}))) as { error?: string };
        const msg = errData.error || `请求失败（状态码 ${response.status}）`;
        setErrorMsg(msg);
        updateLastAssistantMessage('');
        setStreaming(false);
        return;
      }

      const reader = response.body?.getReader();
      if (!reader) {
        setErrorMsg('浏览器不支持流式读取响应，请刷新后重试。');
        setStreaming(false);
        return;
      }

      const decoder = new TextDecoder('utf-8');
      let buffer = '';
      let accumulated = '';

      while (true) {
        const { value, done } = await reader.read();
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
      setErrorMsg('网络请求中断，请检查连接后重试。');
    } finally {
      setStreaming(false);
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
      setCopiedId(id);
      setTimeout(() => setCopiedId(null), 1500);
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
    <div className="flex-1 min-h-0 flex flex-col lg:flex-row overflow-hidden bg-slate-50">
      {/* Left Context & Role Configuration Rail */}
      <aside className="w-full lg:w-80 xl:w-88 shrink-0 bg-white border-b lg:border-b-0 lg:border-r border-slate-200 flex flex-col overflow-y-auto max-h-60 lg:max-h-none">
        <div className="p-4 sm:p-5 space-y-5">
          <div>
            <h1 className="font-display text-base font-bold text-slate-950">
              多轮追问与推演助手
            </h1>
            <p className="mt-1 text-xs text-slate-500 leading-relaxed">
              结合当前语料库概念定义展开多轮追问，对话结果可直接沉淀为概念卡片的「追问与推演」训练语料。
            </p>
          </div>

          {/* Concept Context Selector */}
          <div>
            <label className="block text-xs font-semibold text-slate-700 mb-1.5">
              绑定库内概念上下文
            </label>
            <select
              value={chatConceptId}
              onChange={(e) => {
                setChatConceptId(e.target.value);
                setSavedNotice('');
              }}
              className="w-full rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-900 focus:bg-white focus:border-blue-600 focus:outline-none"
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
              <p className="mt-2 text-xs text-slate-600 bg-slate-50 border border-slate-200 rounded-lg p-2.5 leading-relaxed">
                <span className="font-medium text-slate-800">当前定义：</span>
                {boundConcept.definition || '（待填写）'}
              </p>
            )}
          </div>

          {/* Role / System Instruction Selector */}
          <div>
            <label className="block text-xs font-semibold text-slate-700 mb-1.5">
              对话角色（System Instruction）
            </label>
            <div className="space-y-1.5">
              {CHAT_ROLES.map((role) => {
                const selected = chatRoleId === role.id;
                return (
                  <button
                    key={role.id}
                    type="button"
                    onClick={() => setChatRoleId(role.id)}
                    className={`w-full text-left px-3 py-2 rounded-lg border transition-colors ${
                      selected
                        ? 'border-blue-600 bg-blue-50/70 text-blue-950'
                        : 'border-slate-200 bg-white hover:bg-slate-50 text-slate-800'
                    }`}
                  >
                    <div className="text-xs font-semibold">{role.label}</div>
                    <div className="mt-0.5 text-[11px] text-slate-500 leading-snug">
                      {role.desc}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Model Selector */}
          <div>
            <label className="block text-xs font-semibold text-slate-700 mb-1.5">
              推理模型模式
            </label>
            <div className="grid grid-cols-2 p-0.5 bg-slate-100 rounded-lg">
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
                  className={`py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap ${
                    chatModel === m.id
                      ? 'bg-white text-slate-950 shadow-2xs'
                      : 'text-slate-600 hover:text-slate-900'
                  }`}
                >
                  {m.label}
                </button>
              ))}
            </div>
            <p className="mt-1.5 text-[11px] font-mono text-slate-400">
              {chatModel}
            </p>
          </div>
        </div>
      </aside>

      {/* Right Scrollable Multi-turn Chat Workspace */}
      <main className="flex-1 min-h-0 flex flex-col bg-white overflow-hidden">
        {/* Thread Top Strip */}
        <div className="px-4 sm:px-6 py-3 border-b border-slate-200 flex flex-wrap items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-2 text-xs text-slate-600 min-w-0">
            <span className="font-semibold text-slate-900 whitespace-nowrap">
              {activeRole.label}
            </span>
            <span aria-hidden="true">·</span>
            <span className="truncate">
              {boundConcept ? `当前主题：${boundConcept.title}` : '全库通识模式'}
            </span>
            <span aria-hidden="true">·</span>
            <span className="tabular-nums whitespace-nowrap">
              {Math.floor(completedTurns.length / 2)} 轮对话
            </span>
          </div>

          <div className="flex items-center gap-2 shrink-0">
            {canSaveToConcept && (
              <button
                type="button"
                onClick={handleSaveAsDialogueBranch}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-blue-700 bg-blue-50 hover:bg-blue-100 border border-blue-200 rounded-lg transition-colors whitespace-nowrap"
              >
                <BookmarkPlus className="w-3.5 h-3.5" />
                <span>写入「{boundConcept?.title}」追问分支</span>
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
                className="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium text-slate-600 hover:text-red-700 hover:bg-slate-100 disabled:opacity-40 rounded-lg transition-colors whitespace-nowrap"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>清空会话</span>
              </button>
            )}
          </div>
        </div>

        {/* Saved Feedback */}
        {savedNotice && (
          <div className="px-4 sm:px-6 py-2 bg-emerald-50 border-b border-emerald-200 flex items-center justify-between gap-3 text-xs text-emerald-900 shrink-0">
            <span>{savedNotice}</span>
            {boundConcept && (
              <button
                type="button"
                onClick={() => {
                  selectNode(boundConcept.id, true);
                  setActiveTab('graph');
                }}
                className="font-semibold text-emerald-800 hover:underline whitespace-nowrap"
              >
                前往卡片编辑器查看
              </button>
            )}
          </div>
        )}

        {/* Scrollable Message Thread */}
        <div className="flex-1 overflow-y-auto px-4 sm:px-6 py-5">
          {chatMessages.length === 0 ? (
            <div className="max-w-2xl mx-auto py-8 sm:py-12 space-y-6">
              <div>
                <h2 className="font-display text-lg font-bold text-slate-950">
                  开始围绕概念展开严谨追问
                </h2>
                <p className="mt-1 text-sm text-slate-600 leading-relaxed">
                  当前角色为「{activeRole.label}」：{activeRole.desc}。你可以直接输入问题，或点击下方示范追问发起第一轮对话。
                </p>
              </div>

              <div className="space-y-2.5">
                <div className="text-xs font-semibold text-slate-500">建议开场追问</div>
                {starterPrompts.map((prompt, idx) => (
                  <button
                    key={idx}
                    type="button"
                    onClick={() => sendMessage(prompt)}
                    className="w-full text-left px-4 py-3 rounded-lg border border-slate-200 bg-slate-50/60 hover:bg-white hover:border-blue-400 text-sm text-slate-800 transition-colors leading-relaxed"
                  >
                    {prompt}
                  </button>
                ))}
              </div>
            </div>
          ) : (
            <div className="max-w-3xl mx-auto space-y-5">
              {chatMessages.map((msg, idx) => {
                const isUser = msg.role === 'user';
                const isLastEmptyAssistant =
                  !isUser && idx === chatMessages.length - 1 && !msg.text && streaming;

                return (
                  <div
                    key={msg.id}
                    className={`flex flex-col ${isUser ? 'items-end' : 'items-start'}`}
                  >
                    <div className="mb-1 flex items-center gap-2 text-[11px] text-slate-500">
                      <span className="font-medium">
                        {isUser ? '协作者 (U)' : `${activeRole.label} (A)`}
                      </span>
                      {!isUser && msg.text && (
                        <button
                          type="button"
                          onClick={() => handleCopy(msg.id, msg.text)}
                          className="inline-flex items-center gap-1 text-slate-400 hover:text-slate-700"
                        >
                          {copiedId === msg.id ? (
                            <>
                              <Check className="w-3 h-3 text-emerald-600" />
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
                      className={`max-w-[90%] sm:max-w-[82%] rounded-xl px-4 py-3 text-sm leading-relaxed whitespace-pre-wrap break-words ${
                        isUser
                          ? 'bg-blue-700 text-white'
                          : 'bg-slate-50 border border-slate-200 text-slate-900'
                      }`}
                    >
                      {isLastEmptyAssistant ? (
                        <span className="inline-flex items-center gap-2 text-xs text-slate-500">
                          <Loader2 className="w-3.5 h-3.5 animate-spin text-blue-600" />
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
                <div className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 flex items-start gap-2.5 text-xs text-red-900">
                  <AlertCircle className="w-4 h-4 text-red-600 shrink-0 mt-0.5" />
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
                      className="inline-flex items-center gap-1 text-red-700 hover:underline font-medium"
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
        <div className="p-3 sm:px-6 sm:py-4 border-t border-slate-200 bg-white shrink-0">
          <div className="max-w-3xl mx-auto flex items-end gap-2.5">
            <textarea
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={handleKeyDown}
              rows={2}
              placeholder="输入追问内容、边界反例或待拆解概念（Enter 发送，Shift+Enter 换行）..."
              className="flex-1 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2.5 text-sm text-slate-900 placeholder:text-slate-400 focus:bg-white focus:border-blue-600 focus:outline-none focus:ring-2 focus:ring-blue-100 resize-none leading-relaxed"
            />
            <button
              type="button"
              onClick={() => sendMessage()}
              disabled={!input.trim() || streaming}
              className="h-11 px-4 inline-flex items-center justify-center gap-1.5 text-sm font-medium text-white bg-blue-700 hover:bg-blue-800 disabled:bg-slate-300 rounded-xl transition-colors whitespace-nowrap shrink-0"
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
