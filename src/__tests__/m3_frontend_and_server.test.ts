import assert from 'node:assert/strict';
import http from 'node:http';
import { after, before, describe, test } from 'node:test';
import {
  isTauriRuntime,
  loadWorkspaceFromTauriOrServerSeed,
  normalizeDagReport,
  normalizeDiffLines,
  pollGithubDeviceTokenViaBridge,
  refreshContributionStatusesViaBridge,
  submitPrViaBridge,
} from '../bridge/tauriBridge';
import { buildDagReport } from '../engine/dagEngine';
import {
  checkCardIdCollision,
  resolveMarkdownCardIdEdit,
  shouldRefreshMarkdownSource,
} from '../engine/editorSync';
import { parseConceptMarkdown } from '../engine/parser';
import type { ConceptCard, LogicCard, RepoConfig } from '../engine/types';
import { stripQuotedSpans, validateCorpus } from '../engine/validator';
import { useCorpusStore } from '../store/useCorpusStore';

describe('validator & bridge normalization', () => {
  test('two-tier style validation strips quotes in negative examples & logic premise', () => {
    const concepts: ConceptCard[] = [
      {
        id: 'base_anchor',
        title: '观测基元',
        status: 'anchor',
        aliases: [],
        definition: '可直接记录的物理事件。',
        anchorCriterion: '可由传感器或观察者复核。',
        examples: [
          {
            id: 'ex1',
            kind: 'negative',
            content: '某文章宣称“认知就像一座灯塔”，但未给出可观测判据。',
            reason: '缺少可检验条件。',
          },
        ],
        dialogues: [],
      },
      {
        id: 'bad_metaphor',
        title: '修辞概念',
        status: 'active',
        aliases: [],
        definition: '认知好比一把钥匙，基于 [[观测基元]]。',
        anchorCriterion: '',
        examples: [
          {
            id: 'ex2',
            kind: 'negative',
            content: '未引用底层基元。',
            reason: '违背结构要求。',
          },
        ],
        dialogues: [],
      },
    ];

    const logicCards: LogicCard[] = [
      {
        id: 'logic_quote',
        title: '引述驳斥题',
        category: 'fallacy',
        relatedConcepts: ['base_anchor'],
        premise: '对方论证中写道「逻辑就像一把万能钥匙」，要求按 [[观测基元]] 驳斥。',
        steps: ['第一步拆解对方偷换了因果链条。', '第二步指出缺少可观测验证。'],
        conclusion: '原命题不成立。',
      },
    ];

    const dag = buildDagReport(concepts, logicCards);
    const report = validateCorpus(concepts, logicCards, dag);
    assert.equal(report.errorCount, 0);
    // Quoted metaphor in negative example & logic premise should NOT warn, while unquoted metaphor in bad_metaphor definition MUST warn
    const anchorWarnings = (report.byCardId['base_anchor'] || []).filter(
      (i) => i.code === 'STYLE_METAPHOR'
    );
    assert.equal(anchorWarnings.length, 0);
    const logicWarnings = (report.byCardId['logic_quote'] || []).filter(
      (i) => i.code === 'STYLE_METAPHOR'
    );
    assert.equal(logicWarnings.length, 0);
    const badWarnings = (report.byCardId['bad_metaphor'] || []).filter(
      (i) => i.code === 'STYLE_METAPHOR'
    );
    assert.equal(badWarnings.length, 1);
    assert.equal(stripQuotedSpans('a「就像」b').trim(), 'a b');
  });

  test('detects cycle A->B->C->A and blocks submit', () => {
    const concepts: ConceptCard[] = [
      {
        id: 'cyc_a',
        title: '甲',
        status: 'active',
        aliases: [],
        definition: '依赖 [[乙]]',
        anchorCriterion: '',
        examples: [{ id: 'e1', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
      {
        id: 'cyc_b',
        title: '乙',
        status: 'active',
        aliases: [],
        definition: '依赖 [[丙]]',
        anchorCriterion: '',
        examples: [{ id: 'e2', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
      {
        id: 'cyc_c',
        title: '丙',
        status: 'active',
        aliases: [],
        definition: '依赖 [[甲]]',
        anchorCriterion: '',
        examples: [{ id: 'e3', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
    ];

    const dag = buildDagReport(concepts, []);
    assert.ok(dag.cycles.length >= 1);
    const report = validateCorpus(concepts, [], dag);
    assert.equal(report.canSubmit, false);
    assert.ok(report.errorCount >= 3);
  });

  test('normalizes Rust DagReport arrays -> Set<string> and DiffLine.kind -> type', () => {
    const dag = normalizeDagReport({
      nodes: {},
      edges: [],
      cycles: [],
      cyclicNodeIds: ['a', 'b'],
      cyclicEdgeIds: ['a->b'],
      redLinks: [],
      maxDepth: 2,
      depthDistribution: { 0: 1, 2: 1 },
      termToNodeId: {},
    });
    assert.equal(dag.cyclicNodeIds instanceof Set, true);
    assert.equal(dag.cyclicNodeIds.has('a'), true);
    assert.equal(dag.cyclicEdgeIds.has('a->b'), true);

    const diff = normalizeDiffLines([
      { kind: 'added', text: '+ line', newLine: 1 },
      { kind: 'removed', text: '- old', oldLine: 1 },
      { kind: 'same', text: 'ctx', oldLine: 2, newLine: 2 },
    ]);
    assert.equal(diff[0].type, 'added');
    assert.equal(diff[1].type, 'removed');
    assert.equal(diff[2].type, 'same');
  });

  test('applySyncedSnapshot preserves dirty local drafts', () => {
    useCorpusStore.getState().resetToSeedCorpus();
    const created = useCorpusStore.getState().createConcept('本地未提交');
    useCorpusStore.getState().updateConcept(created.id, {
      ...created,
      definition: '依赖 [[经验]] 的本地草稿。',
    });

    const res = useCorpusStore.getState().applySyncedSnapshot(
      [
        {
          id: 'remote_new',
          content:
            '---\nid: remote_new\ntitle: 远端新词\nstatus: anchor\n---\n\n## 直白定义\n来自远端。\n\n## 观测判据\n可观测。\n\n## 边界与反例\n- [反例] 空 — 缺判据。\n',
        },
      ],
      []
    );
    assert.ok(res.preservedDirtyIds.includes(created.id));
    const currentConcepts = useCorpusStore.getState().concepts;
    assert.ok(currentConcepts.some((c) => c.id === created.id));
    assert.ok(currentConcepts.some((c) => c.id === 'remote_new'));
    useCorpusStore.getState().resetToSeedCorpus();
  });

  test('tauriBridge routes via window.__TAURI_INTERNALS__ when present', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    const calls: Array<{ cmd: string; args?: Record<string, unknown> }> = [];
    const callbacks = new Map<number, (payload: unknown) => void>();
    let nextCb = 1;

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        transformCallback: (fn: (payload: unknown) => void) => {
          const id = nextCb++;
          callbacks.set(id, fn);
          return id;
        },
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          calls.push({ cmd, args });
          if (cmd === 'load_workspace_state') {
            return {
              workspaceDir: '/sandbox/workspace',
              defaultExportDir: '/sandbox/exports',
              concepts: [],
              logicCards: [],
              baselineConcepts: {},
              baselineLogic: {},
              repoConfig: {
                platform: 'github',
                owner: 'u',
                repo: 'r',
                baseBranch: 'main',
                conceptsDir: 'concepts',
                logicDir: 'logic',
                oauthClientId: 'cid',
                token: '',
                username: '',
              },
              contributions: [],
              lastSyncedAt: null,
              dagReport: {
                nodes: {},
                edges: [],
                cycles: [],
                cyclicNodeIds: ['x'],
                cyclicEdgeIds: [],
                redLinks: [],
                maxDepth: 0,
                depthDistribution: {},
                termToNodeId: {},
              },
              validationReport: {
                issues: [],
                byCardId: {},
                errorCount: 0,
                warningCount: 0,
                infoCount: 0,
                canSubmit: true,
              },
              draftChanges: [],
            };
          }
          if (cmd === 'github_device_code_poll') {
            return {
              status: 'authorized',
              access_token: 'tok_xyz',
              username: 'alice',
            };
          }
          if (cmd === 'plugin:event|listen') return 77;
          if (cmd === 'plugin:event|unlisten') return null;
          if (cmd === 'submit_pr') {
            return {
              record: {
                id: 'rec_1',
                timestamp: '2026-12-03T00:00:00Z',
                platform: 'github',
                repoFullName: 'u/r',
                branchName: 'contrib/test',
                prUrl: 'https://github.com/u/r/pull/9',
                prNumber: 9,
                title: 'test pr',
                changedCount: 1,
                status: 'submitted',
              },
              state: {
                workspaceDir: '/sandbox/workspace',
                defaultExportDir: '/sandbox/exports',
                concepts: [],
                logicCards: [],
                baselineConcepts: {},
                baselineLogic: {},
                repoConfig: {
                  platform: 'github',
                  owner: 'u',
                  repo: 'r',
                  baseBranch: 'main',
                  conceptsDir: 'concepts',
                  logicDir: 'logic',
                  oauthClientId: 'cid',
                  token: 'tok_xyz',
                  username: 'alice',
                },
                contributions: [],
                lastSyncedAt: null,
                dagReport: {
                  nodes: {},
                  edges: [],
                  cycles: [],
                  cyclicNodeIds: [],
                  cyclicEdgeIds: [],
                  redLinks: [],
                  maxDepth: 0,
                  depthDistribution: {},
                  termToNodeId: {},
                },
                validationReport: {
                  issues: [],
                  byCardId: {},
                  errorCount: 0,
                  warningCount: 0,
                  infoCount: 0,
                  canSubmit: true,
                },
                draftChanges: [],
              },
            };
          }
          if (cmd === 'refresh_contribution_statuses') {
            return {
              workspaceDir: '/sandbox/workspace',
              defaultExportDir: '/sandbox/exports',
              concepts: [],
              logicCards: [],
              baselineConcepts: {},
              baselineLogic: {},
              repoConfig: {
                platform: 'github',
                owner: 'u',
                repo: 'r',
                baseBranch: 'main',
                conceptsDir: 'concepts',
                logicDir: 'logic',
                oauthClientId: 'cid',
                token: 'tok_xyz',
                username: 'alice',
              },
              contributions: [
                {
                  id: 'rec_1',
                  timestamp: '2026-12-03T00:00:00Z',
                  platform: 'github',
                  repoFullName: 'u/r',
                  branchName: 'contrib/test',
                  prUrl: 'https://github.com/u/r/pull/9',
                  prNumber: 9,
                  title: 'test pr',
                  changedCount: 1,
                  status: 'merged',
                },
              ],
              lastSyncedAt: null,
              dagReport: {
                nodes: {},
                edges: [],
                cycles: [],
                cyclicNodeIds: [],
                cyclicEdgeIds: [],
                redLinks: [],
                maxDepth: 0,
                depthDistribution: {},
                termToNodeId: {},
              },
              validationReport: {
                issues: [],
                byCardId: {},
                errorCount: 0,
                warningCount: 0,
                infoCount: 0,
                canSubmit: true,
              },
              draftChanges: [],
            };
          }
          return {};
        },
      },
    };

    try {
      assert.equal(isTauriRuntime(), true);
      const ws = await loadWorkspaceFromTauriOrServerSeed();
      assert.ok(ws);
      assert.equal(ws.workspaceDir, '/sandbox/workspace');
      assert.equal(ws.dagReport.cyclicNodeIds.has('x'), true);

      const cfg: RepoConfig = {
        platform: 'github',
        owner: 'u',
        repo: 'r',
        baseBranch: 'main',
        conceptsDir: 'concepts',
        logicDir: 'logic',
        oauthClientId: 'cid',
        token: '',
        username: '',
      };
      const poll = await pollGithubDeviceTokenViaBridge(cfg, 'dev_code');
      assert.deepEqual(poll, {
        status: 'authorized',
        accessToken: 'tok_xyz',
        username: 'alice',
      });

      const pr = await submitPrViaBridge({
        config: { ...cfg, token: 'tok_xyz' },
        prTitle: 'test',
        prBody: 'body',
        changes: [],
        onProgress: () => {},
      });
      assert.equal(pr.mode, 'tauri');
      assert.equal(pr.record.prNumber, 9);

      const refreshed = await refreshContributionStatusesViaBridge(
        { ...cfg, token: 'tok_xyz' },
        [pr.record]
      );
      assert.equal(refreshed.mode, 'tauri');
      if (refreshed.mode === 'tauri') {
        assert.equal(refreshed.state.contributions[0].status, 'merged');
      }
      assert.ok(calls.some((c) => c.cmd === 'plugin:event|unlisten'));
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
    }
  });

  test('claimRedLink in Tauri mode invokes ONLY claim_redlink without save_concept_card', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    const invokedCommands: string[] = [];

    useCorpusStore.getState().resetToSeedCorpus();
    const initialConcepts = useCorpusStore.getState().concepts;

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          invokedCommands.push(cmd);
          if (cmd === 'claim_redlink') {
            const term = String(args?.term || '新红链');
            const claimedCard: ConceptCard = {
              id: 'claimed_term',
              title: term,
              status: 'active',
              aliases: [],
              definition: '',
              anchorCriterion: '',
              examples: [
                {
                  id: 'ex_init_claimed_term',
                  kind: 'negative',
                  content: '',
                  reason: '',
                },
              ],
              dialogues: [],
            };
            const nextConcepts = [...initialConcepts, claimedCard];
            return {
              card: claimedCard,
              state: {
                workspaceDir: '/sandbox/workspace',
                defaultExportDir: '/sandbox/exports',
                concepts: nextConcepts,
                logicCards: useCorpusStore.getState().logicCards,
                baselineConcepts: useCorpusStore.getState().baselineConcepts,
                baselineLogic: useCorpusStore.getState().baselineLogic,
                repoConfig: useCorpusStore.getState().repoConfig,
                contributions: [],
                lastSyncedAt: null,
                dagReport: {
                  nodes: {},
                  edges: [],
                  cycles: [],
                  cyclicNodeIds: [],
                  cyclicEdgeIds: [],
                  redLinks: [],
                  maxDepth: 1,
                  depthDistribution: {},
                  termToNodeId: {},
                },
                validationReport: {
                  issues: [],
                  byCardId: {},
                  errorCount: 0,
                  warningCount: 0,
                  infoCount: 0,
                  canSubmit: true,
                },
                draftChanges: [],
              },
            };
          }
          throw new Error(`Unexpected IPC command: ${cmd}`);
        },
      },
    };

    try {
      useCorpusStore.getState().setActiveTab('redlinks');
      useCorpusStore.getState().claimRedLink('待认领词条');
      await new Promise((r) => setTimeout(r, 20));

      assert.deepEqual(invokedCommands, ['claim_redlink']);
      const st = useCorpusStore.getState();
      assert.equal(st.activeTab, 'graph');
      assert.equal(st.selectedNodeId, 'claimed_term');
      assert.ok(st.concepts.some((c) => c.id === 'claimed_term'));
      assert.equal(st.lastBridgeError, null);
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
      useCorpusStore.getState().resetToSeedCorpus();
    }
  });

  test('updateConcept rolls back rejected ID (../evil) on Tauri error and sets lastBridgeError', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    useCorpusStore.getState().resetToSeedCorpus();
    const target = useCorpusStore.getState().concepts[0];
    assert.ok(target);
    const seqBefore = useCorpusStore.getState().externalSyncSeq;

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string) => {
          if (cmd === 'save_concept_card') {
            throw '卡片 ID「../evil」包含非法路径字符。';
          }
          return {};
        },
      },
    };

    try {
      useCorpusStore.getState().updateConcept(target.id, { ...target, id: '../evil' });
      await new Promise((r) => setTimeout(r, 20));

      const st = useCorpusStore.getState();
      assert.equal(st.concepts.some((c) => c.id === '../evil'), false);
      assert.equal(st.concepts.some((c) => c.id === target.id), true);
      assert.equal(st.selectedNodeId, target.id);
      assert.equal(st.lastBridgeError, '卡片 ID「../evil」包含非法路径字符。');
      assert.ok(st.externalSyncSeq > seqBefore);

      st.clearBridgeError();
      assert.equal(useCorpusStore.getState().lastBridgeError, null);
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
      useCorpusStore.getState().resetToSeedCorpus();
    }
  });

  test('Markdown rawText preservation across Tauri roundtrip echo vs refresh on revertConceptDraft', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    useCorpusStore.getState().resetToSeedCorpus();
    const target = useCorpusStore.getState().concepts[0];
    assert.ok(target);

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          const st = useCorpusStore.getState();
          if (cmd === 'save_concept_card') {
            const card = args?.card as ConceptCard;
            return {
              workspaceDir: '/sandbox/workspace',
              defaultExportDir: '/sandbox/exports',
              concepts: st.concepts.map((c) => (c.id === card.id ? { ...card } : c)),
              logicCards: st.logicCards,
              baselineConcepts: st.baselineConcepts,
              baselineLogic: st.baselineLogic,
              repoConfig: st.repoConfig,
              contributions: st.contributions,
              lastSyncedAt: null,
              dagReport: {
                nodes: {},
                edges: [],
                cycles: [],
                cyclicNodeIds: [],
                cyclicEdgeIds: [],
                redLinks: [],
                maxDepth: 1,
                depthDistribution: {},
                termToNodeId: {},
              },
              validationReport: st.validationReport,
              draftChanges: st.draftChanges,
            };
          }
          if (cmd === 'revert_draft') {
            return {
              workspaceDir: '/sandbox/workspace',
              defaultExportDir: '/sandbox/exports',
              concepts: st.concepts,
              logicCards: st.logicCards,
              baselineConcepts: st.baselineConcepts,
              baselineLogic: st.baselineLogic,
              repoConfig: st.repoConfig,
              contributions: st.contributions,
              lastSyncedAt: null,
              dagReport: {
                nodes: {},
                edges: [],
                cycles: [],
                cyclicNodeIds: [],
                cyclicEdgeIds: [],
                redLinks: [],
                maxDepth: 1,
                depthDistribution: {},
                termToNodeId: {},
              },
              validationReport: st.validationReport,
              draftChanges: [],
            };
          }
          return {};
        },
      },
    };

    try {
      const initialSeq = useCorpusStore.getState().externalSyncSeq;

      // Local Markdown edit (including id change) should not refresh rawText on optimistic render or Tauri echo
      assert.equal(
        shouldRefreshMarkdownSource({
          mode: 'markdown',
          isLocalTextareaEdit: true,
          idChanged: true,
          externalChanged: false,
        }),
        false
      );

      useCorpusStore.getState().updateConcept(target.id, {
        ...target,
        definition: `${target.definition} 本地编辑`,
      });
      await new Promise((r) => setTimeout(r, 20));

      const afterEchoSeq = useCorpusStore.getState().externalSyncSeq;
      assert.equal(afterEchoSeq, initialSeq);
      assert.equal(
        shouldRefreshMarkdownSource({
          mode: 'markdown',
          isLocalTextareaEdit: false,
          idChanged: false,
          externalChanged: afterEchoSeq !== initialSeq,
        }),
        false
      );

      // Revert draft MUST increment externalSyncSeq so Markdown textarea refreshes
      useCorpusStore.getState().revertConceptDraft(target.id);
      await new Promise((r) => setTimeout(r, 20));

      const afterRevertSeq = useCorpusStore.getState().externalSyncSeq;
      assert.ok(afterRevertSeq > afterEchoSeq);
      assert.equal(
        shouldRefreshMarkdownSource({
          mode: 'markdown',
          isLocalTextareaEdit: false,
          idChanged: false,
          externalChanged: afterRevertSeq !== afterEchoSeq,
        }),
        true
      );
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
      useCorpusStore.getState().resetToSeedCorpus();
    }
  });

  test('parser preserves [[term|display]] inside boundary examples without splitting mid-link', () => {
    const md = [
      '---',
      'id: pipe_test',
      'title: 管道符测试',
      'status: active',
      '---',
      '',
      '## 直白定义',
      '依赖 [[经验|过去经验]]。',
      '',
      '## 边界与反例',
      '- [反例] 使用了 [[经验|过去经验]] 的例子 | 原因：测试管道分隔。',
      '- [正例] 仅包含 [[稳定|稳态]] 的正例',
      '',
    ].join('\n');

    const card = parseConceptMarkdown(md, 'pipe_test');
    assert.equal(card.examples.length, 2);
    assert.equal(card.examples[0].kind, 'negative');
    assert.equal(card.examples[0].content, '使用了 [[经验|过去经验]] 的例子');
    assert.equal(card.examples[0].reason, '测试管道分隔。');
    assert.equal(card.examples[1].kind, 'positive');
    assert.equal(card.examples[1].content, '仅包含 [[稳定|稳态]] 的正例');
    assert.equal(card.examples[1].reason, '');
  });

  test('updateConcept rejects colliding ID rename without clobbering or invoking Tauri IPC', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    const invokedCommands: string[] = [];

    useCorpusStore.getState().resetToSeedCorpus();
    const initialConcepts = useCorpusStore.getState().concepts;
    const cardA = initialConcepts.find((c) => c.id === 'knowledge') || initialConcepts[0];
    const cardB = initialConcepts.find((c) => c.id === 'person') || initialConcepts[1];
    assert.ok(cardA && cardB && cardA.id !== cardB.id);

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string, args?: Record<string, unknown>) => {
          invokedCommands.push(cmd);
          if (cmd === 'save_concept_card') {
            const orig = args?.originalId as string;
            const saved = args?.card as ConceptCard;
            const st = useCorpusStore.getState();
            return {
              workspaceDir: '/sandbox/workspace',
              defaultExportDir: '/sandbox/exports',
              concepts: st.concepts.map((c) => (c.id === orig || c.id === saved.id ? saved : c)),
              logicCards: st.logicCards,
              baselineConcepts: st.baselineConcepts,
              baselineLogic: st.baselineLogic,
              repoConfig: st.repoConfig,
              contributions: st.contributions,
              lastSyncedAt: null,
              dagReport: {
                nodes: {},
                edges: [],
                cycles: [],
                cyclicNodeIds: [],
                cyclicEdgeIds: [],
                redLinks: [],
                maxDepth: 1,
                depthDistribution: {},
                termToNodeId: {},
              },
              validationReport: st.validationReport,
              draftChanges: st.draftChanges,
            };
          }
          throw new Error(`Unexpected IPC command: ${cmd}`);
        },
      },
    };

    try {
      // Simulate typing person -> knowledge (colliding mid-keystroke)
      useCorpusStore.getState().updateConcept(cardB.id, {
        ...cardB,
        id: cardA.id,
        title: '被临时改名测试',
      });
      await new Promise((r) => setTimeout(r, 20));

      const afterCollision = useCorpusStore.getState();
      assert.equal(invokedCommands.length, 0);
      assert.equal(afterCollision.concepts.length, initialConcepts.length);
      assert.equal(new Set(afterCollision.concepts.map((c) => c.id)).size, initialConcepts.length);
      assert.equal(
        afterCollision.concepts.find((c) => c.id === cardA.id)?.title,
        cardA.title
      );
      assert.equal(
        afterCollision.concepts.find((c) => c.id === cardB.id)?.title,
        cardB.title
      );
      assert.ok(afterCollision.lastBridgeError?.includes(cardA.id));

      // Now finish typing non-colliding ID knowledge_v2
      const nextId = `${cardA.id}_v2`;
      useCorpusStore.getState().updateConcept(cardB.id, {
        ...cardB,
        id: nextId,
      });
      await new Promise((r) => setTimeout(r, 20));

      const afterValidRename = useCorpusStore.getState();
      assert.deepEqual(invokedCommands, ['save_concept_card']);
      assert.equal(afterValidRename.lastBridgeError, null);
      assert.equal(afterValidRename.concepts.length, initialConcepts.length);
      assert.equal(new Set(afterValidRename.concepts.map((c) => c.id)).size, initialConcepts.length);
      assert.equal(
        afterValidRename.concepts.find((c) => c.id === cardA.id)?.title,
        cardA.title
      );
      assert.equal(
        afterValidRename.concepts.find((c) => c.id === nextId)?.title,
        cardB.title
      );
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
      useCorpusStore.getState().resetToSeedCorpus();
    }
  });

  test('updateLogicCard rejects colliding ID rename without duplicating or invoking Tauri IPC', async () => {
    const prevWindow = (globalThis as Record<string, unknown>).window;
    const invokedCommands: string[] = [];

    useCorpusStore.getState().resetToSeedCorpus();
    const initialLogic = useCorpusStore.getState().logicCards;
    assert.ok(initialLogic.length >= 2);
    const cardA = initialLogic[0];
    const cardB = initialLogic[1];

    (globalThis as Record<string, unknown>).window = {
      __TAURI_INTERNALS__: {
        invoke: async (cmd: string) => {
          invokedCommands.push(cmd);
          return {};
        },
      },
    };

    try {
      useCorpusStore.getState().updateLogicCard(cardB.id, {
        ...cardB,
        id: cardA.id,
        title: '碰撞逻辑标题',
      });
      await new Promise((r) => setTimeout(r, 20));

      const st = useCorpusStore.getState();
      assert.equal(invokedCommands.length, 0);
      assert.equal(st.logicCards.length, initialLogic.length);
      assert.equal(new Set(st.logicCards.map((l) => l.id)).size, initialLogic.length);
      assert.equal(st.logicCards.find((l) => l.id === cardA.id)?.title, cardA.title);
      assert.equal(st.logicCards.find((l) => l.id === cardB.id)?.title, cardB.title);
      assert.ok(st.lastBridgeError?.includes(cardA.id));
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as Record<string, unknown>).window;
      } else {
        (globalThis as Record<string, unknown>).window = prevWindow;
      }
      useCorpusStore.getState().resetToSeedCorpus();
    }
  });

  test('editorSync collision helpers keep activeId on transient collision and clear on non-colliding ID', () => {
    const existing = [{ id: 'knowledge' }, { id: 'person' }];

    // Form-mode collision check
    assert.equal(
      checkCardIdCollision({
        activeId: 'person',
        candidateId: 'knowledge',
        existingCards: existing,
      }),
      'knowledge'
    );
    assert.equal(
      checkCardIdCollision({
        activeId: 'person',
        candidateId: 'person',
        existingCards: existing,
      }),
      null
    );
    assert.equal(
      checkCardIdCollision({
        activeId: 'person',
        candidateId: 'knowledge_v2',
        existingCards: existing,
      }),
      null
    );

    // Markdown-mode prefix sequence: person -> knowledg -> knowledge -> knowledge_v2
    const step1 = resolveMarkdownCardIdEdit({
      activeId: 'person',
      parsed: { id: 'knowledg', title: '人' },
      existingCards: existing,
    });
    assert.equal(step1.collidingId, null);
    assert.equal(step1.nextCard.id, 'knowledg');

    const step2 = resolveMarkdownCardIdEdit({
      activeId: 'knowledg',
      parsed: { id: 'knowledge', title: '人（已编辑）' },
      existingCards: [{ id: 'knowledge' }, { id: 'knowledg' }],
    });
    assert.equal(step2.collidingId, 'knowledge');
    assert.equal(step2.nextCard.id, 'knowledg');
    assert.equal(step2.nextCard.title, '人（已编辑）');

    const step3 = resolveMarkdownCardIdEdit({
      activeId: 'knowledg',
      parsed: { id: 'knowledge_v2', title: '人（已编辑）' },
      existingCards: [{ id: 'knowledge' }, { id: 'knowledg' }],
    });
    assert.equal(step3.collidingId, null);
    assert.equal(step3.nextCard.id, 'knowledge_v2');
  });
});

describe('server.ts Express REST endpoints', () => {
  let appServer: http.Server;
  let mockGitServer: http.Server;
  let appBaseUrl: string;
  let mockGitBaseUrl: string;
  let giteePostContentsBody: Record<string, unknown> | null = null;

  before(async () => {
    process.env.WORLDTREE_NO_LISTEN = '1';
    const { app } = await import('../../server');

    mockGitServer = http.createServer((req, res) => {
      const url = new URL(req.url || '/', 'http://127.0.0.1');
      const chunks: Buffer[] = [];
      req.on('data', (c) => chunks.push(c));
      req.on('end', () => {
        const rawBody = Buffer.concat(chunks).toString('utf8');
        let jsonBody: Record<string, unknown> = {};
        try {
          if (rawBody) jsonBody = JSON.parse(rawBody);
        } catch {
          // ignore
        }

        res.setHeader('Content-Type', 'application/json');

        if (req.method === 'POST' && url.pathname === '/login/device/code') {
          res.end(
            JSON.stringify({
              device_code: 'dc_1',
              user_code: '1234-5678',
              verification_uri: 'https://github.com/login/device',
              interval: 5,
            })
          );
          return;
        }
        if (req.method === 'POST' && url.pathname === '/oauth/token') {
          res.end(JSON.stringify({ access_token: 'gitee_oauth_tok' }));
          return;
        }
        if (req.method === 'GET' && url.pathname === '/user') {
          res.end(JSON.stringify({ login: 'mock_user' }));
          return;
        }
        if (req.method === 'GET' && url.pathname === '/repos/mock_user/worldtree') {
          res.end(JSON.stringify({ full_name: 'mock_user/worldtree' }));
          return;
        }
        if (req.method === 'POST' && url.pathname === '/repos/mock_user/worldtree/branches') {
          res.statusCode = 201;
          res.end(JSON.stringify({ name: jsonBody.branch_name }));
          return;
        }
        if (
          req.method === 'GET' &&
          url.pathname === '/repos/mock_user/worldtree/contents/concepts/new_item.md'
        ) {
          res.statusCode = 404;
          res.end(JSON.stringify({ message: 'Not Found' }));
          return;
        }
        if (
          req.method === 'POST' &&
          url.pathname === '/repos/mock_user/worldtree/contents/concepts/new_item.md'
        ) {
          giteePostContentsBody = jsonBody;
          res.statusCode = 201;
          res.end(JSON.stringify({ content: { sha: 'sha_new' } }));
          return;
        }
        if (req.method === 'POST' && url.pathname === '/repos/org/worldtree/pulls') {
          res.statusCode = 201;
          res.end(JSON.stringify({ number: 88, html_url: 'https://gitee.com/org/worldtree/pulls/88' }));
          return;
        }
        if (req.method === 'GET' && url.pathname === '/repos/org/worldtree/pulls/88') {
          res.end(
            JSON.stringify({
              number: 88,
              state: 'open',
              html_url: 'https://gitee.com/org/worldtree/pulls/88',
              title: 'Gitee PR',
              head: { ref: 'contrib/new_item' },
            })
          );
          return;
        }

        res.statusCode = 404;
        res.end(JSON.stringify({ message: `Unhandled ${req.method} ${url.pathname}` }));
      });
    });

    await new Promise<void>((resolve) => mockGitServer.listen(0, '127.0.0.1', resolve));
    const mockAddr = mockGitServer.address() as { port: number };
    mockGitBaseUrl = `http://127.0.0.1:${mockAddr.port}`;

    appServer = http.createServer(app);
    await new Promise<void>((resolve) => appServer.listen(0, '127.0.0.1', resolve));
    const appAddr = appServer.address() as { port: number };
    appBaseUrl = `http://127.0.0.1:${appAddr.port}`;
  });

  after(async () => {
    await new Promise<void>((resolve) => appServer?.close(() => resolve()));
    await new Promise<void>((resolve) => mockGitServer?.close(() => resolve()));
  });

  test('GET /api/corpus/seed returns 8 concepts and 3 logic cards', async () => {
    const res = await fetch(`${appBaseUrl}/api/corpus/seed`);
    assert.equal(res.status, 200);
    const data = (await res.json()) as { concepts: unknown[]; logic: unknown[] };
    assert.equal(data.concepts.length, 8);
    assert.equal(data.logic.length, 3);
  });

  test('Gitee OAuth URL, exchange, submit-pr (with branch on POST /contents), and pr-status', async () => {
    const urlRes = await fetch(`${appBaseUrl}/api/gitee/oauth-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        clientId: 'cid_g',
        redirectUri: 'http://127.0.0.1:4321/cb',
        state: 's1',
        oauthBaseUrl: mockGitBaseUrl,
      }),
    });
    assert.equal(urlRes.status, 200);
    const urlJson = (await urlRes.json()) as { url: string };
    assert.ok(urlJson.url.includes('client_id=cid_g'));

    const exRes = await fetch(`${appBaseUrl}/api/gitee/oauth-exchange`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        clientId: 'cid_g',
        clientSecret: 'sec_g',
        code: 'code_1',
        redirectUri: 'http://127.0.0.1:4321/cb',
        apiBaseUrl: mockGitBaseUrl,
        oauthBaseUrl: mockGitBaseUrl,
      }),
    });
    assert.equal(exRes.status, 200);
    const exJson = (await exRes.json()) as { accessToken: string; username: string };
    assert.equal(exJson.accessToken, 'gitee_oauth_tok');
    assert.equal(exJson.username, 'mock_user');

    const prRes = await fetch(`${appBaseUrl}/api/git/submit-pr`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        platform: 'gitee',
        owner: 'org',
        repo: 'worldtree',
        baseBranch: 'master',
        token: exJson.accessToken,
        prTitle: 'Test Gitee PR',
        prBody: 'Report',
        branchSlug: 'new_item',
        apiBaseUrl: mockGitBaseUrl,
        changes: [
          {
            path: 'concepts/new_item.md',
            action: 'added',
            afterContent: '# Test',
          },
        ],
      }),
    });
    assert.equal(prRes.status, 200);
    const prJson = (await prRes.json()) as { success: boolean; prNumber: number; branchName: string };
    assert.equal(prJson.success, true);
    assert.equal(prJson.prNumber, 88);
    assert.ok(giteePostContentsBody);
    assert.equal(giteePostContentsBody.branch, prJson.branchName);

    const statusRes = await fetch(`${appBaseUrl}/api/git/pr-status`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        platform: 'gitee',
        owner: 'org',
        repo: 'worldtree',
        prNumber: 88,
        token: exJson.accessToken,
        apiBaseUrl: mockGitBaseUrl,
      }),
    });
    assert.equal(statusRes.status, 200);
    const statusJson = (await statusRes.json()) as { status: string; prNumber: number };
    assert.equal(statusJson.status, 'open');
    assert.equal(statusJson.prNumber, 88);
  });
});
