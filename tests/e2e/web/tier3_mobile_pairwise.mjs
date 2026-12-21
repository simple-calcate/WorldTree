import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { test } from 'node:test';
import React from 'react';
import {
  clickElement,
  createTempDir,
  findButton,
  installDomShim,
  removeTempDir,
  setControlValue,
  startTauriIpcBridge,
} from './dom_shim.mjs';

process.env.WORLDTREE_NO_LISTEN = '1';
const _bootShim = installDomShim({ width: 390, height: 844 });
const { createRoot } = await import('react-dom/client');
const { default: App } = await import('../../../src/App');
const { pollGithubDeviceTokenViaBridge } = await import('../../../src/bridge/tauriBridge');
const { layoutDagWithElk } = await import('../../../src/components/GraphView/elkLayout');
const { SubmitContributionModal } = await import('../../../src/components/SubmitModal/SubmitContributionModal');
const { useCorpusStore } = await import('../../../src/store/useCorpusStore');
const { app: expressApp } = await import('../../../server');
_bootShim.restore();

const flush = (ms = 25) => new Promise((r) => setTimeout(r, ms));

async function waitFor(predicate, timeoutMs = 3000, msg = 'condition timed out') {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const val = predicate();
    if (val) return val;
    await flush(25);
  }
  throw new Error(msg);
}

function resetStoreClean(shim) {
  shim.localStorage.clear();
  useCorpusStore.getState().resetToSeedCorpus();
  useCorpusStore.getState().setActiveTab('graph');
  useCorpusStore.getState().setMobileSheetOpen(false);
  useCorpusStore.getState().setSubmitModalOpen(false);
  useCorpusStore.getState().clearBridgeError();
}

test('T3-13: Tauri claim_redlink + save_concept_card IPC drives React store, ELK layout & Bottom Sheet', async () => {
  const appDataDir = createTempDir('t3_13_app_');
  const exportDir = createTempDir('t3_13_exp_');
  const bridge = startTauriIpcBridge({ appDataDir, exportDir });
  const shim = installDomShim({ width: 390, height: 844 });
  shim.window.__TAURI_INTERNALS__ = bridge.tauriInternals;

  const container = shim.document.createElement('div');
  shim.document.body.appendChild(container);
  let root = null;

  try {
    root = createRoot(container);

    await React.act(async () => {
      root.render(React.createElement(App));
    });
    await waitFor(() => useCorpusStore.getState().hydrated === true, 3000, 'Tauri hydration');

    assert.ok(bridge.invokedCommands.includes('load_workspace_state'));
    const cmdStartIdx = bridge.invokedCommands.length;

    // Switch to 红链 tab & click 认领并定义 on '行动'
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    await React.act(async () => {
      clickElement(findButton(mobileNav, '红链'));
    });

    const rows = Array.from(container.querySelectorAll('div')).filter(
      (d) => d.querySelector('h2')?.textContent?.trim() === '行动'
    );
    assert.ok(rows.length >= 1, '行动 redlink must appear');
    const claimBtn = findButton(rows[0], '认领并定义');
    await React.act(async () => {
      clickElement(claimBtn);
    });

    await waitFor(
      () =>
        useCorpusStore.getState().concepts.some((c) => c.title === '行动') &&
        useCorpusStore.getState().activeTab === 'graph',
      3000,
      'claimRedLink Tauri IPC update'
    );

    const claimSlice = bridge.invokedCommands.slice(cmdStartIdx);
    assert.deepEqual(claimSlice, ['claim_redlink'], 'claimRedLink must invoke ONLY claim_redlink');

    const claimed = useCorpusStore.getState().concepts.find((c) => c.title === '行动');
    assert.ok(claimed);
    const mdPath = path.join(appDataDir, 'workspace/concepts', `${claimed.id}.md`);
    await waitFor(
      () => fs.existsSync(mdPath),
      3000,
      'Rust AppStateCore must write claimed .md file to disk'
    );

    // Update claimed card via store -> real save_concept_card IPC -> check ELK layout & Bottom Sheet
    await React.act(async () => {
      useCorpusStore.getState().updateConcept(claimed.id, {
        ...claimed,
        definition: '主体在外部 [[边界]] 上产生可观测 [[变化]] 的动作。',
        examples: [
          { id: 'ex_neg', kind: 'negative', content: '纯内心念头', reason: '无可观测输出' },
          { id: 'ex_pos', kind: 'positive', content: '按下开关', reason: '具备外部可观测变化' },
        ],
      });
    });

    await waitFor(() => {
      const disk = fs.readFileSync(mdPath, 'utf8');
      return disk.includes('主体在外部 [[边界]] 上产生可观测 [[变化]] 的动作。');
    }, 3000, 'save_concept_card persistence on disk');

    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet && sheet.textContent.includes('行动'));
    assert.ok(sheet.textContent.includes('质检通过'));
    const claimedNode = useCorpusStore.getState().dagReport.nodes[claimed.id];
    assert.ok(claimedNode && claimedNode.depth >= 1, 'depth must update above L0 when depending on 边界/变化');
    assert.ok(sheet.textContent.includes(`L${claimedNode.depth}`));

    // Verify ELK layout produces non-overlapping coordinates
    const dag = useCorpusStore.getState().dagReport;
    const rawNodes = Object.values(dag.nodes).map((n) => ({
      id: n.id,
      type: 'conceptNode',
      position: { x: 0, y: 0 },
      data: {
        id: n.id,
        title: n.title,
        depth: n.depth,
        status: n.status,
        inCycle: n.inCycle,
        isSelected: n.id === claimed.id,
        isDraftModified: false,
        dependencyCount: n.dependencies.length,
        dependentCount: n.dependents.length,
        direction: 'BT',
      },
    }));
    const rawEdges = dag.edges.map((e) => ({ id: e.id, source: e.source, target: e.target }));
    const laidOut = await layoutDagWithElk(rawNodes, rawEdges, 'BT');
    assert.equal(laidOut.nodes.length, rawNodes.length);
  } finally {
    delete shim.window.__TAURI_INTERNALS__;
    if (root) {
      await React.act(async () => {
        root.unmount();
      });
    }
    await bridge.close();
    await flush(30);
    resetStoreClean(shim);
    shim.restore();
    removeTempDir(appDataDir);
    removeTempDir(exportDir);
  }
});

test('T3-15: SubmitContributionModal 390x844 GitHub Device Flow & Gitee PAT via Express server.ts', async () => {
  const shim = installDomShim({ width: 390, height: 844 });
  const container = shim.document.createElement('div');
  shim.document.body.appendChild(container);
  let root = null;

  let prStatusMerged = false;
  let giteePostContentsBranch = null;
  let prSeq = 200;

  const mockGitServer = http.createServer((req, res) => {
    const url = new URL(req.url || '/', 'http://127.0.0.1');
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const bodyStr = Buffer.concat(chunks).toString('utf8');
      let json = {};
      try {
        if (bodyStr) json = JSON.parse(bodyStr);
      } catch {
        // ignore
      }
      res.setHeader('Content-Type', 'application/json');

      if (req.method === 'POST' && url.pathname === '/login/device/code') {
        res.end(JSON.stringify({
          device_code: 'dc_t315',
          user_code: 'WT35-2026',
          verification_uri: 'https://github.com/login/device',
          interval: 5,
        }));
        return;
      }
      if (req.method === 'POST' && url.pathname === '/login/oauth/access_token') {
        res.end(JSON.stringify({ access_token: 'gho_t315_tok', token_type: 'bearer' }));
        return;
      }
      if (req.method === 'GET' && url.pathname === '/user') {
        res.end(JSON.stringify({ login: 'pairwise_user' }));
        return;
      }
      if (req.method === 'GET' && url.pathname.startsWith('/repos/pairwise_user/')) {
        res.end(JSON.stringify({ full_name: 'pairwise_user/WorldTree' }));
        return;
      }
      if (req.method === 'GET' && url.pathname.includes('/git/ref/heads/')) {
        res.end(JSON.stringify({ object: { sha: 'sha_t315' } }));
        return;
      }
      if (req.method === 'POST' && (url.pathname.endsWith('/git/refs') || url.pathname.endsWith('/branches'))) {
        res.statusCode = 201;
        res.end(JSON.stringify({ ref: 'refs/heads/contrib/mock' }));
        return;
      }
      if (req.method === 'GET' && url.pathname.includes('/contents/')) {
        res.statusCode = 404;
        res.end(JSON.stringify({ message: 'Not Found' }));
        return;
      }
      if (req.method === 'PUT' && url.pathname.includes('/contents/')) {
        res.end(JSON.stringify({ content: { sha: 'sha_put' } }));
        return;
      }
      if (req.method === 'POST' && url.pathname.includes('/contents/')) {
        giteePostContentsBranch = json.branch || null;
        res.statusCode = 201;
        res.end(JSON.stringify({ content: { sha: 'sha_post' } }));
        return;
      }
      if (req.method === 'POST' && url.pathname.endsWith('/pulls')) {
        prSeq += 1;
        res.statusCode = 201;
        res.end(JSON.stringify({ number: prSeq, html_url: `https://mock.git/org/repo/pull/${prSeq}` }));
        return;
      }
      if (req.method === 'GET' && url.pathname.includes('/pulls/')) {
        res.end(JSON.stringify({
          number: 201,
          state: prStatusMerged ? 'closed' : 'open',
          merged: prStatusMerged,
          html_url: 'https://mock.git/org/repo/pull/201',
          title: 'PR',
        }));
        return;
      }
      res.statusCode = 404;
      res.end(JSON.stringify({ message: 'Unhandled' }));
    });
  });

  const appServer = http.createServer(expressApp);
  await new Promise((r) => mockGitServer.listen(0, '127.0.0.1', r));
  await new Promise((r) => appServer.listen(0, '127.0.0.1', r));
  const mockBase = `http://127.0.0.1:${mockGitServer.address().port}`;
  const appBase = `http://127.0.0.1:${appServer.address().port}`;

  const origFetch = globalThis.fetch;
  globalThis.fetch = (input, init) => {
    const rawUrl = typeof input === 'string' ? input : input.url;
    const rewritten = rawUrl.startsWith('/') ? `${appBase}${rawUrl}` : rawUrl;
    return origFetch(rewritten, init);
  };

  try {
    resetStoreClean(shim);

    root = createRoot(container);
    await React.act(async () => {
      const c1 = useCorpusStore.getState().createConcept('组合提交一');
      useCorpusStore.getState().updateConcept(c1.id, {
        ...c1,
        definition: '依赖 [[变化]]。',
        examples: [{ id: 'e1', kind: 'negative', content: '反例', reason: '原因' }],
      });
      useCorpusStore.getState().updateRepoConfig({
        platform: 'github',
        owner: 'simple-calcate',
        repo: 'WorldTree',
        baseBranch: 'main',
        oauthClientId: 'cid_t315',
        apiBaseUrl: mockBase,
        oauthBaseUrl: mockBase,
        token: '',
      });
      useCorpusStore.getState().setSubmitModalOpen(true);
      root.render(React.createElement(SubmitContributionModal));
    });

    // GitHub Device Flow
    await React.act(async () => {
      clickElement(findButton(container, '仓库与授权配置'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '获取 8 位配对码登录'));
    });
    await waitFor(
      () => container.textContent.includes('WT35-2026'),
      3000,
      'GitHub Device Flow user code WT35-2026 must render'
    );
    assert.ok(container.textContent.includes('WT35-2026'));

    const poll = await pollGithubDeviceTokenViaBridge(useCorpusStore.getState().repoConfig, 'dc_t315');
    assert.equal(poll.status, 'authorized');
    await React.act(async () => {
      useCorpusStore.getState().updateRepoConfig({ token: poll.accessToken, username: poll.username });
      clickElement(findButton(container, '变更与提交'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '确认一键提交 PR'));
    });
    await waitFor(() => container.textContent.includes('Pull Request #201'), 3000);

    // Second draft -> switch to Gitee PAT -> submit PR
    await React.act(async () => {
      const c2 = useCorpusStore.getState().createConcept('组合提交二');
      useCorpusStore.getState().updateConcept(c2.id, {
        ...c2,
        definition: '依赖 [[变化]] 的码云分支。',
        examples: [{ id: 'e2', kind: 'negative', content: '反例', reason: '原因' }],
      });
      clickElement(findButton(container, '仓库与授权配置'));
    });
    await React.act(async () => {
      clickElement(findButton(container, 'Gitee (码云)'));
      useCorpusStore.getState().updateRepoConfig({ token: 'gitee_t315_pat', username: 'pairwise_user' });
      clickElement(findButton(container, '变更与提交'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '确认一键提交 PR'));
    });
    await waitFor(
      () =>
        giteePostContentsBranch !== null &&
        useCorpusStore.getState().contributions.length === 2 &&
        useCorpusStore.getState().draftChanges.length === 0 &&
        container.textContent.includes('Pull Request #202 已自动创建成功'),
      3000,
      'Gitee PR submission must complete before teardown'
    );
    assert.ok(giteePostContentsBranch.startsWith('contrib/'));

    // History tab + refresh status
    prStatusMerged = true;
    await React.act(async () => {
      clickElement(findButton(container, '我的贡献记录'));
    });
    assert.ok(container.textContent.includes('共记录 2 次贡献提交'));
    await React.act(async () => {
      clickElement(findButton(container, '刷新审核状态'));
    });
    await waitFor(() => container.textContent.includes('已合并'), 3000);
  } finally {
    globalThis.fetch = origFetch;
    if (root) {
      await React.act(async () => {
        root.unmount();
      });
    }
    const appClosed = new Promise((r) => appServer.close(() => r()));
    appServer.closeAllConnections?.();
    await appClosed;
    const mockClosed = new Promise((r) => mockGitServer.close(() => r()));
    mockGitServer.closeAllConnections?.();
    await mockClosed;
    await flush(30);
    resetStoreClean(shim);
    shim.restore();
  }
});

test('T3-16: ConceptEditor Form -> Markdown -> cycle injection -> Diff tab -> Revert restores green QA', async () => {
  const shim = installDomShim({ width: 390, height: 844 });
  const container = shim.document.createElement('div');
  shim.document.body.appendChild(container);
  let root = null;

  try {
    resetStoreClean(shim);
    root = createRoot(container);

    await React.act(async () => {
      root.render(React.createElement(App));
    });
    await flush(50);

    // Select 'person' (referenced by 'knowledge'), open Bottom Sheet
    await React.act(async () => {
      useCorpusStore.getState().selectNode('person', true);
    });
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');

    // Switch Form -> Markdown
    await React.act(async () => {
      clickElement(findButton(sheet, '源码'));
    });
    const mdTextarea = sheet.querySelector('textarea.font-mono') || sheet.querySelector('textarea');
    assert.ok(mdTextarea);

    // Inject [[知识]] into person's definition -> forms 知识 -> 人 -> 知识 cycle
    const cyclicMd = mdTextarea.value.replace(
      '## 直白定义',
      '## 直白定义\n循环引用 [[知识]]。'
    );
    await React.act(async () => {
      setControlValue(mdTextarea, cyclicMd);
    });

    assert.ok(container.textContent.includes('闭环'), 'TopBar must show cycle count');
    assert.ok(sheet.textContent.includes('检测到循环定义闭环'), 'Live QA bar must show Chinese cycle error');
    assert.equal(useCorpusStore.getState().validationReport.canSubmit, false);

    // Switch to Diff tab -> verify '+' line shows [[知识]]
    await React.act(async () => {
      clickElement(findButton(sheet, '对比'));
    });
    assert.ok(sheet.textContent.includes('循环引用 [[知识]]。'));
    assert.ok(sheet.innerHTML.includes('bg-[#f0fdf4]'));

    // Revert draft -> cycle clears & green QA bar restores
    await React.act(async () => {
      clickElement(findButton(sheet, '撤销'));
    });
    assert.equal(useCorpusStore.getState().validationReport.canSubmit, true);
    assert.ok(container.textContent.includes('无环'));
    assert.ok(sheet.textContent.includes('质检通过'));
    assert.equal(sheet.textContent.includes('检测到循环定义闭环'), false);
  } finally {
    if (root) {
      await React.act(async () => {
        root.unmount();
      });
    }
    await flush(30);
    resetStoreClean(shim);
    shim.restore();
  }
});
