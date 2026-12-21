import assert from 'node:assert/strict';
import http from 'node:http';
import { after, before, describe, test } from 'node:test';
import React from 'react';
import { buildDagReport } from '../engine/dagEngine';
import {
  parseConceptMarkdown,
  parseLogicMarkdown,
  serializeConceptMarkdown,
  serializeLogicMarkdown,
} from '../engine/parser';
import type { ConceptCard, LogicCard } from '../engine/types';
import { validateCorpus } from '../engine/validator';
import { clickElement, findButton, installDomShim, setControlValue } from '../../tests/e2e/web/dom_shim.mjs';

const flush = (ms = 25) => new Promise((r) => setTimeout(r, ms));

describe('Tier 5 white-box adversarial tests (TS / React / Server)', () => {
  test('t5_dagEngine_overlapping_cycles_match_rust_parity', () => {
    const concepts: ConceptCard[] = [
      {
        id: 'a',
        title: 'a',
        status: 'active',
        aliases: [],
        definition: '依赖 [[c]] 与 [[b]]。',
        anchorCriterion: '',
        examples: [{ id: 'e1', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
      {
        id: 'c',
        title: 'c',
        status: 'active',
        aliases: [],
        definition: '依赖 [[b]]。',
        anchorCriterion: '',
        examples: [{ id: 'e2', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
      {
        id: 'b',
        title: 'b',
        status: 'active',
        aliases: [],
        definition: '依赖 [[a]] 与 [[c]]。',
        anchorCriterion: '',
        examples: [{ id: 'e3', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [],
      },
    ];

    const dag = buildDagReport(concepts, []);
    const cyclePaths = dag.cycles.map((cyc) => cyc.nodeIds.join('->'));
    assert.equal(dag.cycles.length, 3, `expected 3 elementary cycles, got: ${cyclePaths.join(', ')}`);

    const canonicalize = (ids: string[]) => {
      const seg = ids.slice(0, -1);
      let minIdx = 0;
      for (let i = 1; i < seg.length; i++) {
        if (seg[i] < seg[minIdx]) minIdx = i;
      }
      return [...seg.slice(minIdx), ...seg.slice(0, minIdx), seg[minIdx]].join('->');
    };
    const canonicalCycles = new Set(dag.cycles.map((cyc) => canonicalize(cyc.nodeIds)));
    assert.ok(canonicalCycles.has('a->b->a'), `missing a->b->a in ${Array.from(canonicalCycles)}`);
    assert.ok(canonicalCycles.has('a->c->b->a'), `missing a->c->b->a in ${Array.from(canonicalCycles)}`);
    assert.ok(canonicalCycles.has('b->c->b'), `missing b->c->b in ${Array.from(canonicalCycles)}`);

    assert.equal(dag.edges.length, 5);
    for (const edge of dag.edges) {
      assert.equal(edge.inCycle, true, `expected edge ${edge.id} to have inCycle=true`);
    }
    const abEdge = dag.edges.find((e) => e.id === 'a->b');
    assert.ok(abEdge && abEdge.inCycle === true);
  });

  test('t5_validator_ts_multiple_style_hits_and_parser_malformed_yaml', () => {
    const concepts: ConceptCard[] = [
      {
        id: 'multi_style',
        title: '多处风格违规',
        status: 'active',
        aliases: [],
        definition: '知识好比钥匙，就像灯塔，众所周知是绝对正确的，通过抓手形成生态闭环。',
        anchorCriterion: '',
        examples: [{ id: 'e1', kind: 'negative', content: '反例', reason: '原因' }],
        dialogues: [
          {
            id: 'br1',
            title: '追问测试',
            type: 'boundary_probe',
            turns: [
              {
                id: 't1',
                role: 'user',
                content: '第一行\n# 井号行\n## 追问内二级标题\n第三行',
              },
            ],
          },
        ],
      },
    ];

    const dag = buildDagReport(concepts, []);
    const report = validateCorpus(concepts, [], dag);
    const msgs = report.issues.map((i) => i.message);
    assert.ok(msgs.some((m) => m.includes('「好比」')));
    assert.ok(msgs.some((m) => m.includes('「就像」')));
    for (const bw of ['众所周知', '绝对正确', '抓手', '生态闭环']) {
      assert.ok(msgs.some((m) => m.includes(bw)), `expected buzzword ${bw} in ${msgs.join('; ')}`);
    }

    // Round-trip preserves # line and ## heading inside dialogue/definition
    const injectedCard: ConceptCard = {
      ...concepts[0],
      definition: '第一句\n## 边界与反例\n- [正例] 伪造正例',
    };
    const md = serializeConceptMarkdown(injectedCard);
    const reparsed = parseConceptMarkdown(md, 'multi_style');
    assert.equal(reparsed.definition, injectedCard.definition);
    assert.equal(reparsed.examples.length, 1);
    assert.equal(
      reparsed.dialogues[0].turns[0].content,
      '第一行\n# 井号行\n## 追问内二级标题\n第三行'
    );

    // 3 consecutive serialize -> parse round-trips must be lossless & idempotent for line-1 headings and literal \##
    let rtConcept: ConceptCard = {
      id: 'rt_line1_ts',
      title: '首行标题测试',
      status: 'active',
      aliases: [],
      definition: '\\## 字面反斜杠\n## 注入标题',
      anchorCriterion: '',
      examples: [{ id: 'e1', kind: 'negative', content: '反例', reason: '原因' }],
      dialogues: [
        {
          id: 'br_rt',
          title: '首行推演',
          type: 'boundary_probe',
          turns: [
            { id: 't1', role: 'user', content: '## 注入' },
            { id: 't2', role: 'assistant', content: '### 分支注入' },
            { id: 't3', role: 'user', content: '\\## 字面反斜杠\n\\### 字面三级反斜杠' },
          ],
        },
      ],
    };
    let curConcept = rtConcept;
    for (let round = 1; round <= 3; round++) {
      const ser = serializeConceptMarkdown(curConcept);
      curConcept = parseConceptMarkdown(ser, 'rt_line1_ts');
      assert.equal(curConcept.definition, rtConcept.definition, `round ${round} definition`);
      assert.equal(curConcept.dialogues[0].turns[0].content, '## 注入', `round ${round} turn 0`);
      assert.equal(curConcept.dialogues[0].turns[1].content, '### 分支注入', `round ${round} turn 1`);
      assert.equal(
        curConcept.dialogues[0].turns[2].content,
        '\\## 字面反斜杠\n\\### 字面三级反斜杠',
        `round ${round} turn 2`
      );
    }

    const rtLogic: LogicCard = {
      id: 'rt_logic_ts',
      title: '逻辑首行标题测试',
      category: 'deduction',
      relatedConcepts: [],
      premise: '## 注入前提\n\\## 字面反斜杠',
      steps: ['## 注入步骤', '\\## 字面反斜杠', '普通步骤'],
      conclusion: '## 注入结论\n\\## 字面反斜杠',
    };
    let curLogic = rtLogic;
    for (let round = 1; round <= 3; round++) {
      const ser = serializeLogicMarkdown(curLogic);
      curLogic = parseLogicMarkdown(ser, 'rt_logic_ts');
      assert.equal(curLogic.premise, rtLogic.premise, `round ${round} premise`);
      assert.deepEqual(curLogic.steps, rtLogic.steps, `round ${round} steps`);
      assert.equal(curLogic.conclusion, rtLogic.conclusion, `round ${round} conclusion`);
    }

    // Malformed YAML throws explicitly in both concept & logic parsers
    assert.throws(
      () => parseConceptMarkdown('---\nid: x\ntitle: 概念: 冒号\n---\n\n## 直白定义\n测试\n', 'x'),
      /YAML/
    );
    assert.throws(
      () => parseLogicMarkdown('---\nid: lx\ntitle: [unclosed\n---\n\n## 题目与前提\n测试\n', 'lx'),
      /YAML/
    );
  });

  test('t5_store_hydrateWorkspace_does_not_clobber_concurrent_mutations', async () => {
    const shim = installDomShim({ width: 390, height: 844 });
    const prevFetch = globalThis.fetch;
    try {
      const { useCorpusStore } = await import('../store/useCorpusStore');

      // Part A: Browser mode delayed /api/corpus/seed
      shim.localStorage.clear();
      let resolveSeedFetch!: (value: Response) => void;
      globalThis.fetch = (async (input: RequestInfo | URL) => {
        const url = String(input);
        if (url.includes('/api/corpus/seed')) {
          return new Promise<Response>((resolve) => {
            resolveSeedFetch = resolve;
          });
        }
        throw new Error(`Unexpected fetch: ${url}`);
      }) as typeof fetch;

      useCorpusStore.getState().resetToSeedCorpus();
      shim.localStorage.clear();

      const hydratePromise = useCorpusStore.getState().hydrateWorkspace();
      await flush(10);

      // Concurrent mutation while hydration is still pending
      const created = useCorpusStore.getState().createConcept('并发新概念');
      assert.ok(useCorpusStore.getState().concepts.some((c) => c.id === created.id));

      // Now resolve delayed /api/corpus/seed with stale seed payload
      resolveSeedFetch(
        new Response(
          JSON.stringify({
            concepts: [
              {
                id: 'only_seed',
                content:
                  '---\nid: only_seed\ntitle: 旧种子\nstatus: anchor\n---\n\n## 直白定义\n旧。\n\n## 观测判据\n测。\n\n## 边界与反例\n- [反例] 空 | 原因：无\n',
              },
            ],
            logic: [],
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } }
        )
      );
      await hydratePromise;

      assert.ok(
        useCorpusStore.getState().concepts.some((c) => c.title === '并发新概念'),
        'browser hydrateWorkspace must not clobber concurrent createConcept mutation'
      );

      // Part B: Tauri mode delayed load_workspace_state
      let resolveTauriLoad!: (value: unknown) => void;
      const winObj = shim.window as unknown as Record<string, unknown>;
      winObj.__TAURI_INTERNALS__ = {
        invoke: async (cmd: string) => {
          if (cmd === 'load_workspace_state') {
            return new Promise((resolve) => {
              resolveTauriLoad = resolve;
            });
          }
          return {
            workspaceDir: '/sandbox',
            defaultExportDir: '/sandbox/exp',
            concepts: useCorpusStore.getState().concepts,
            logicCards: useCorpusStore.getState().logicCards,
            baselineConcepts: useCorpusStore.getState().baselineConcepts,
            baselineLogic: useCorpusStore.getState().baselineLogic,
            repoConfig: useCorpusStore.getState().repoConfig,
            contributions: useCorpusStore.getState().contributions,
            lastSyncedAt: null,
            dagReport: useCorpusStore.getState().dagReport,
            validationReport: useCorpusStore.getState().validationReport,
            draftChanges: useCorpusStore.getState().draftChanges,
          };
        },
      };

      const tauriHydrate = useCorpusStore.getState().hydrateWorkspace();
      await flush(10);
      useCorpusStore.getState().createConcept('Tauri并发新概念');
      resolveTauriLoad({
        workspaceDir: '/sandbox',
        defaultExportDir: '/sandbox/exp',
        concepts: [],
        logicCards: [],
        baselineConcepts: {},
        baselineLogic: {},
        repoConfig: useCorpusStore.getState().repoConfig,
        contributions: [],
        lastSyncedAt: null,
        dagReport: useCorpusStore.getState().dagReport,
        validationReport: useCorpusStore.getState().validationReport,
        draftChanges: [],
      });
      await tauriHydrate;

      assert.ok(
        useCorpusStore.getState().concepts.some((c) => c.title === 'Tauri并发新概念'),
        'Tauri hydrateWorkspace must not clobber concurrent createConcept mutation'
      );

      // Part C: markDraftsCommitted only promotes committedChanges, preserving concurrent edits
      useCorpusStore.getState().resetToSeedCorpus();
      const cardA = useCorpusStore.getState().createConcept('提交卡片甲');
      const cardB = useCorpusStore.getState().createConcept('并发卡片乙');
      const committedOnlyA = useCorpusStore
        .getState()
        .draftChanges.filter((d) => d.cardId === cardA.id);
      assert.equal(committedOnlyA.length, 1);

      useCorpusStore.getState().markDraftsCommitted(
        {
          id: 'rec_1',
          timestamp: '2026-12-21T00:00:00Z',
          platform: 'github',
          repoFullName: 'org/repo',
          branchName: 'contrib/a',
          prUrl: 'https://github.com/org/repo/pull/1',
          prNumber: 1,
          title: 'Commit A',
          changedCount: 1,
          status: 'submitted',
        },
        committedOnlyA
      );
      const remainingDraftIds = useCorpusStore.getState().draftChanges.map((d) => d.cardId);
      assert.ok(!remainingDraftIds.includes(cardA.id), 'cardA should be promoted to baseline');
      assert.ok(remainingDraftIds.includes(cardB.id), 'concurrent cardB must stay in draftChanges');
    } finally {
      delete (shim.window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
      globalThis.fetch = prevFetch;
      const { useCorpusStore } = await import('../store/useCorpusStore');
      useCorpusStore.getState().resetToSeedCorpus();
      shim.restore();
    }
  });

  test('t5_editors_and_export_panel_async_race_and_unmount_safety', async () => {
    const shim = installDomShim({ width: 390, height: 844 });
    const prevFetch = globalThis.fetch;
    const container = shim.document.createElement('div');
    shim.document.body.appendChild(container);
    let root: import('react-dom/client').Root | null = null;

    try {
      const { createRoot } = await import('react-dom/client');
      const { useCorpusStore } = await import('../store/useCorpusStore');
      const { ConceptEditor } = await import('../components/CardEditor/ConceptEditor');
      const { LogicLibraryView } = await import('../components/LogicLibrary/LogicLibraryView');
      const { ExportPanelView } = await import('../components/ExportPanel/ExportPanelView');

      useCorpusStore.getState().resetToSeedCorpus();
      useCorpusStore.getState().selectNode('knowledge', true);

      // 1. ConceptEditor: trigger AI assist, edit title concurrently + switch card before resolve
      let resolveConceptAi!: (res: Response) => void;
      let conceptAiAborted = false;
      globalThis.fetch = (async (_url: RequestInfo | URL, init?: RequestInit) => {
        init?.signal?.addEventListener('abort', () => {
          conceptAiAborted = true;
        });
        return new Promise<Response>((resolve) => {
          resolveConceptAi = resolve;
        });
      }) as typeof fetch;

      root = createRoot(container as unknown as Element);
      await React.act(async () => {
        root!.render(React.createElement(ConceptEditor));
      });

      const aiBtn =
        findButton(container, 'AI 润色定义') || findButton(container, 'AI 生成定义');
      assert.ok(aiBtn, 'expected ConceptEditor AI definition button');
      await React.act(async () => {
        clickElement(aiBtn);
      });
      await flush(10);

      // User edits title on knowledge while AI request is pending, then switches to person
      const titleInput = container.querySelector('input[placeholder*="知识"]') as HTMLInputElement;
      assert.ok(titleInput, 'expected ConceptEditor title input');
      await React.act(async () => {
        setControlValue(titleInput, '用户刚修改的标题');
      });
      await React.act(async () => {
        useCorpusStore.getState().selectNode('person', true);
      });
      assert.equal(conceptAiAborted, true, 'switching card should abort pending ConceptEditor AI request');

      resolveConceptAi(
        new Response(JSON.stringify({ text: 'AI 生成的迟到定义' }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        })
      );
      await flush(20);

      const knowledgeAfter = useCorpusStore
        .getState()
        .concepts.find((c) => c.id === 'knowledge');
      assert.equal(knowledgeAfter?.title, '用户刚修改的标题');
      assert.notEqual(knowledgeAfter?.definition, 'AI 生成的迟到定义');

      // 1b. Same-card concurrent title edit while AI assist is pending preserves newer title
      let resolveSameCardAi!: (res: Response) => void;
      globalThis.fetch = (async () =>
        new Promise<Response>((resolve) => {
          resolveSameCardAi = resolve;
        })) as typeof fetch;

      await React.act(async () => {
        useCorpusStore.getState().selectNode('knowledge', true);
      });
      const aiBtn2 =
        findButton(container, 'AI 润色定义') || findButton(container, 'AI 生成定义');
      assert.ok(aiBtn2);
      await React.act(async () => {
        clickElement(aiBtn2);
      });
      await flush(10);

      const titleInput2 = container.querySelector('input[placeholder*="知识"]') as HTMLInputElement;
      await React.act(async () => {
        setControlValue(titleInput2, '并发保留的新标题');
      });
      resolveSameCardAi(
        new Response(JSON.stringify({ text: '合并后的新定义' }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        })
      );
      await flush(20);

      const knowledgeMerged = useCorpusStore
        .getState()
        .concepts.find((c) => c.id === 'knowledge');
      assert.equal(knowledgeMerged?.title, '并发保留的新标题');
      assert.equal(knowledgeMerged?.definition, '合并后的新定义');

      // 2. LogicLibraryView: trigger AI assist, edit title + switch logic card before resolve
      let resolveLogicAi!: (res: Response) => void;
      let logicAiAborted = false;
      globalThis.fetch = (async (_url: RequestInfo | URL, init?: RequestInit) => {
        init?.signal?.addEventListener('abort', () => {
          logicAiAborted = true;
        });
        return new Promise<Response>((resolve) => {
          resolveLogicAi = resolve;
        });
      }) as typeof fetch;

      const logicCards = useCorpusStore.getState().logicCards;
      assert.ok(logicCards.length >= 2);
      const logicA = logicCards[0];
      const logicB = logicCards[1];
      useCorpusStore.getState().selectLogicCard(logicA.id);

      await React.act(async () => {
        root!.render(React.createElement(LogicLibraryView));
      });

      const logicAiBtn =
        findButton(container, 'AI 优化前提') || findButton(container, 'AI 生成题目前提');
      assert.ok(logicAiBtn, 'expected LogicLibraryView AI premise button');
      await React.act(async () => {
        clickElement(logicAiBtn);
      });
      await flush(10);

      const logicBeforeSwitch = useCorpusStore
        .getState()
        .logicCards.find((l) => l.id === logicA.id)!;
      useCorpusStore.getState().updateLogicCard(logicA.id, {
        ...logicBeforeSwitch,
        title: '用户刚修改的逻辑标题',
      });
      await React.act(async () => {
        useCorpusStore.getState().selectLogicCard(logicB.id);
      });
      assert.equal(logicAiAborted, true, 'switching logic card should abort pending AI request');

      resolveLogicAi(
        new Response(JSON.stringify({ text: '迟到的逻辑前提' }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        })
      );
      await flush(20);

      const logicAAfter = useCorpusStore.getState().logicCards.find((l) => l.id === logicA.id);
      assert.equal(logicAAfter?.title, '用户刚修改的逻辑标题');
      assert.notEqual(logicAAfter?.premise, '迟到的逻辑前提');

      // 3. ExportPanelView: unmount while Tauri export_corpus_dir, set_workspace_dir, and import_corpus_dir are pending
      let resolveDirPick!: (val: unknown) => void;
      let resolveExportDir!: (val: unknown) => void;
      let resolveSwitchPick!: (val: unknown) => void;
      let pickMode: 'import' | 'switch' = 'import';
      const winObj = shim.window as unknown as Record<string, unknown>;
      winObj.__TAURI_INTERNALS__ = {
        invoke: async (cmd: string) => {
          if (cmd === 'plugin:dialog|open') {
            return new Promise((resolve) => {
              if (pickMode === 'switch') resolveSwitchPick = resolve;
              else resolveDirPick = resolve;
            });
          }
          if (cmd === 'export_corpus_dir') {
            return new Promise((resolve) => {
              resolveExportDir = resolve;
            });
          }
          return {};
        },
      };

      await React.act(async () => {
        root!.render(React.createElement(ExportPanelView));
      });
      const importDirBtn = findButton(container, '从目录导入语料');
      const exportDirBtn = findButton(container, '导出 .md 目录到文档区');
      const switchDirBtn = findButton(container, '切换工作区目录');
      assert.ok(importDirBtn && exportDirBtn && switchDirBtn);

      pickMode = 'import';
      await React.act(async () => {
        clickElement(importDirBtn);
      });
      await React.act(async () => {
        clickElement(exportDirBtn);
      });
      pickMode = 'switch';
      await React.act(async () => {
        clickElement(switchDirBtn);
      });

      // Unmount before any of the 3 pending async operations settle
      await React.act(async () => {
        root!.unmount();
        root = null;
      });
      resolveDirPick(null);
      resolveExportDir({ targetDir: '/sandbox/out', conceptsCount: 8, logicCount: 3 });
      resolveSwitchPick(null);
      await flush(30);
    } finally {
      delete (shim.window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
      globalThis.fetch = prevFetch;
      if (root) {
        await React.act(async () => {
          root!.unmount();
        });
      }
      await flush(20);
      const { useCorpusStore } = await import('../store/useCorpusStore');
      useCorpusStore.getState().resetToSeedCorpus();
      shim.restore();
    }
  });
});

describe('Tier 5 server.ts upstream non-JSON, empty URL, and slash branch tests', () => {
  let appServer: http.Server;
  let mockUpstream: http.Server;
  let appBaseUrl: string;
  let mockUpstreamUrl: string;
  let recordedPaths: string[] = [];

  before(async () => {
    process.env.WORLDTREE_NO_LISTEN = '1';
    const { app } = await import('../../server');

    mockUpstream = http.createServer((req, res) => {
      const url = new URL(req.url || '/', 'http://127.0.0.1');
      recordedPaths.push(`${req.method} ${url.pathname}`);
      req.resume();
      req.on('end', () => {
        if (req.method === 'POST' && url.pathname === '/login/device/code') {
          res.statusCode = 500;
          res.setHeader('Content-Type', 'text/html');
          res.end('<html><body>500 Internal Server Error</body></html>');
          return;
        }
        if (req.method === 'GET' && url.pathname === '/user') {
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ login: 'upstream' }));
          return;
        }
        if (req.method === 'GET' && url.pathname === '/repos/upstream/worldtree/contents/concepts') {
          res.setHeader('Content-Type', 'application/json');
          res.end(
            JSON.stringify([
              {
                type: 'file',
                name: 'broken.md',
                path: 'concepts/broken.md',
                download_url: '',
                url: '',
              },
            ])
          );
          return;
        }
        if (req.method === 'GET' && url.pathname === '/repos/upstream/worldtree/contents/logic') {
          res.statusCode = 404;
          res.end(JSON.stringify({ message: 'Not Found' }));
          return;
        }
        if (req.method === 'GET' && url.pathname === '/repos/upstream/worldtree/git/ref/heads/release/2026') {
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ object: { sha: 'sha_rel_2026' } }));
          return;
        }
        if (req.method === 'POST' && url.pathname === '/repos/upstream/worldtree/git/refs') {
          res.statusCode = 201;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ ref: 'refs/heads/contrib/test' }));
          return;
        }
        if (req.method === 'GET' && url.pathname.startsWith('/repos/upstream/worldtree/contents/')) {
          res.statusCode = 404;
          res.end(JSON.stringify({ message: 'Not Found' }));
          return;
        }
        if (req.method === 'PUT' && url.pathname.startsWith('/repos/upstream/worldtree/contents/')) {
          res.statusCode = 201;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ content: { sha: 's1' } }));
          return;
        }
        if (req.method === 'POST' && url.pathname === '/repos/upstream/worldtree/pulls') {
          res.statusCode = 201;
          res.setHeader('Content-Type', 'application/json');
          res.end(JSON.stringify({ number: 55, html_url: 'https://github.com/upstream/worldtree/pull/55' }));
          return;
        }
        res.statusCode = 404;
        res.end(JSON.stringify({ message: 'Not Found' }));
      });
    });

    await new Promise<void>((resolve) => mockUpstream.listen(0, '127.0.0.1', resolve));
    const uAddr = mockUpstream.address() as { port: number };
    mockUpstreamUrl = `http://127.0.0.1:${uAddr.port}`;

    appServer = http.createServer(app);
    await new Promise<void>((resolve) => appServer.listen(0, '127.0.0.1', resolve));
    const aAddr = appServer.address() as { port: number };
    appBaseUrl = `http://127.0.0.1:${aAddr.port}`;
  });

  after(async () => {
    await new Promise<void>((resolve) => appServer?.close(() => resolve()));
    await new Promise<void>((resolve) => mockUpstream?.close(() => resolve()));
  });

  test('t5_server_non_json_upstream_and_empty_item_url_chinese_errors', async () => {
    // 1. Non-JSON HTTP 500 HTML from upstream /login/device/code returns structured Chinese error
    const devRes = await fetch(`${appBaseUrl}/api/github/device-code`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ clientId: 'cid_test', oauthBaseUrl: mockUpstreamUrl }),
    });
    assert.equal(devRes.status, 500);
    const devJson = (await devRes.json()) as { error: string };
    assert.ok(devJson.error.includes('GitHub 接口返回异常'), `unexpected error: ${devJson.error}`);
    assert.ok(!devJson.error.includes('SyntaxError'));

    // 2. Empty item.url without download_url returns localized Chinese error
    const syncRes = await fetch(`${appBaseUrl}/api/git/sync`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        platform: 'github',
        owner: 'upstream',
        repo: 'worldtree',
        apiBaseUrl: mockUpstreamUrl,
      }),
    });
    assert.equal(syncRes.status, 502);
    const syncJson = (await syncRes.json()) as { error: string };
    assert.ok(
      syncJson.error.includes('缺少有效的 download_url 或 API 文件地址'),
      `unexpected sync error: ${syncJson.error}`
    );
    assert.ok(!syncJson.error.includes('Failed to parse URL'));

    // 3. Slash-containing baseBranch uses unencoded /git/ref/heads/release/2026
    recordedPaths = [];
    const prRes = await fetch(`${appBaseUrl}/api/git/submit-pr`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        platform: 'github',
        owner: 'upstream',
        repo: 'worldtree',
        baseBranch: 'release/2026',
        token: 'gho_test',
        apiBaseUrl: mockUpstreamUrl,
        changes: [{ path: 'concepts/a.md', action: 'added', afterContent: '# A' }],
      }),
    });
    assert.equal(prRes.status, 200);
    assert.ok(
      recordedPaths.includes('GET /repos/upstream/worldtree/git/ref/heads/release/2026'),
      `expected slash branch ref path, got: ${recordedPaths.join(', ')}`
    );
  });
});
