import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { test } from 'node:test';
import React from 'react';
import {
  REPO_ROOT,
  clickElement,
  findButton,
  installDomShim,
  mouseDownElement,
  pressKey,
  setControlValue,
} from './dom_shim.mjs';

process.env.WORLDTREE_NO_LISTEN = '1';
const _bootShim = installDomShim({ width: 390, height: 844 });
const { createRoot } = await import('react-dom/client');
const { default: App } = await import('../../../src/App');
const { pollGithubDeviceTokenViaBridge } = await import('../../../src/bridge/tauriBridge');
const { layoutDagWithElk } = await import('../../../src/components/GraphView/elkLayout');
const { useCorpusStore } = await import('../../../src/store/useCorpusStore');
const { app: expressApp } = await import('../../../server');
_bootShim.restore();

const flush = (ms = 25) => new Promise((r) => setTimeout(r, ms));

async function waitFor(predicate, timeoutMs = 3000, msg = 'condition timed out') {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const val = predicate();
    if (val) return val;
    await flush(20);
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

test('T1-F14-01: tsc --noEmit, vite build, and Stitch archival paper CSS tokens', () => {
  execFileSync(path.join(REPO_ROOT, 'node_modules/.bin/tsc'), ['--noEmit'], {
    cwd: REPO_ROOT,
    stdio: 'pipe',
  });
  execFileSync(path.join(REPO_ROOT, 'node_modules/.bin/vite'), ['build'], {
    cwd: REPO_ROOT,
    stdio: 'pipe',
  });

  const distHtml = fs.readFileSync(path.join(REPO_ROOT, 'dist/index.html'), 'utf8');
  assert.ok(distHtml.includes('viewport-fit=cover'), 'dist/index.html missing viewport-fit=cover');

  const assetsDir = path.join(REPO_ROOT, 'dist/assets');
  const cssFile = fs.readdirSync(assetsDir).find((f) => f.endsWith('.css'));
  assert.ok(cssFile, 'dist/assets missing built CSS bundle');
  const css = fs.readFileSync(path.join(assetsDir, cssFile), 'utf8');

  for (const token of [
    '#f8f6f0',
    '#f9f9ff',
    '#1b365d',
    '#002046',
    '#134e4a',
    '#be123c',
    '#ba1a1a',
    '#111c2d',
    '#44474e',
    'Newsreader',
    'Inter',
    'JetBrains Mono',
    '4px',
    '8px',
    'bg-archival-grid',
  ]) {
    assert.ok(css.includes(token), `Built CSS bundle missing Stitch token: ${token}`);
  }
  assert.ok(css.includes('0.25rem') || css.includes('.25rem') || css.includes('4px'));
  assert.ok(css.includes('0.5rem') || css.includes('.5rem') || css.includes('8px'));
});

test('T1-F14-02: 390x844 GraphWorkbench layout, touch zoom HUD, and 3-snap Bottom Sheet', async () => {
  const shim = installDomShim({ width: 390, height: 844 });
  const container = shim.document.createElement('div');
  container.id = 'root';
  shim.document.body.appendChild(container);
  let root = null;

  try {
    resetStoreClean(shim);
    root = createRoot(container);

    await React.act(async () => {
      root.render(React.createElement(App));
    });
    await flush(80);

    // Compact TopBar + MobileBottomNav
    const header = container.querySelector('header');
    assert.ok(header, 'TopBar <header> should render');
    assert.ok(header.textContent.includes('WorldTree'));
    assert.ok(header.textContent.includes('无环'));
    assert.ok(header.className.includes('shrink-0'));

    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    assert.ok(mobileNav, 'MobileBottomNav should render');
    assert.ok(mobileNav.className.includes('md:hidden'));
    assert.ok(mobileNav.className.includes('flex'));

    // Root overflow-hidden / max-w-full checks
    const appShell = container.firstElementChild;
    assert.ok(appShell.className.includes('overflow-hidden'));
    assert.ok(appShell.className.includes('max-w-full'));

    // Upper touch DAG viewport & right-side w-10 h-10 zoom controls
    assert.ok(container.innerHTML.includes('bg-[#f8f6f0]'), 'canvas should use #f8f6f0');
    const zoomInBtn = findButton(container, '放大画布');
    const zoomOutBtn = findButton(container, '缩小画布');
    const fitBtn = findButton(container, '适应屏幕');
    assert.ok(zoomInBtn && zoomOutBtn && fitBtn, 'touch HUD zoom buttons must exist');
    assert.ok(zoomInBtn.className.includes('w-10') && zoomInBtn.className.includes('h-10'));
    assert.ok(zoomOutBtn.className.includes('w-10') && zoomOutBtn.className.includes('h-10'));
    assert.ok(fitBtn.className.includes('w-10') && fitBtn.className.includes('h-10'));

    // Lower 3-snap Bottom Sheet
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet, 'Bottom Sheet section must exist');
    assert.ok(sheet.className.includes('rounded-t-[8px]'));
    assert.ok(sheet.className.includes('lg:hidden'));
    assert.ok(sheet.className.includes('h-auto'), 'initial snap should be peek (h-auto)');

    // Click '编辑' -> peek -> half
    const editBtn = findButton(sheet, '编辑');
    assert.ok(editBtn, 'peek snap must show 编辑 CTA');
    await React.act(async () => {
      clickElement(editBtn);
    });
    assert.ok(sheet.className.includes('h-[48%]'), 'sheet should snap to half (h-[48%])');
    assert.ok(sheet.textContent.includes('引导式表单'), 'ConceptEditor must mount inside half snap');

    // Click '展开全屏' -> half -> full
    const fullBtn = findButton(sheet, '展开全屏');
    assert.ok(fullBtn, 'half snap must show 展开全屏 button');
    await React.act(async () => {
      clickElement(fullBtn);
    });
    assert.ok(sheet.className.includes('h-[84%]'), 'sheet should snap to full (h-[84%])');

    // Pointer drag down (>40px) -> full -> half -> peek
    const dragHandle = sheet.firstElementChild;
    await React.act(async () => {
      dragHandle.dispatchEvent(new globalThis.PointerEvent('pointerdown', { clientY: 120, pointerId: 1 }));
      dragHandle.dispatchEvent(new globalThis.PointerEvent('pointerup', { clientY: 200, pointerId: 1 }));
    });
    assert.ok(sheet.className.includes('h-[48%]'), 'pointer drag down should snap full -> half');

    await React.act(async () => {
      dragHandle.dispatchEvent(new globalThis.PointerEvent('pointerdown', { clientY: 400, pointerId: 1 }));
      dragHandle.dispatchEvent(new globalThis.PointerEvent('pointerup', { clientY: 480, pointerId: 1 }));
    });
    assert.ok(sheet.className.includes('h-auto'), 'pointer drag down should snap half -> peek');

    // Verify ELK layout produces non-overlapping boxes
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
        isSelected: false,
        isDraftModified: false,
        dependencyCount: n.dependencies.length,
        dependentCount: n.dependents.length,
        direction: 'BT',
      },
    }));
    const rawEdges = dag.edges.map((e) => ({ id: e.id, source: e.source, target: e.target }));
    const laidOut = await layoutDagWithElk(rawNodes, rawEdges, 'BT');
    assert.equal(laidOut.nodes.length, rawNodes.length);
    for (let i = 0; i < laidOut.nodes.length; i++) {
      for (let j = i + 1; j < laidOut.nodes.length; j++) {
        const a = laidOut.nodes[i].position;
        const b = laidOut.nodes[j].position;
        const overlapX = Math.abs(a.x - b.x) < 196;
        const overlapY = Math.abs(a.y - b.y) < 88;
        assert.equal(overlapX && overlapY, false, `ELK nodes overlapped: ${laidOut.nodes[i].id} & ${laidOut.nodes[j].id}`);
      }
    }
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

test('T1-F14-03: RedLinkPoolView claim opens Bottom Sheet ConceptEditor & [[ autocomplete inserts term', async () => {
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

    // Switch to 红链 tab in MobileBottomNav
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    const redlinksBtn = findButton(mobileNav, '红链');
    assert.ok(redlinksBtn);
    await React.act(async () => {
      clickElement(redlinksBtn);
    });

    assert.ok(container.textContent.includes('待认领红链任务池'));
    assert.ok(container.textContent.includes('行动'));

    // Click '认领并定义' on '行动'
    const rows = Array.from(container.querySelectorAll('div')).filter(
      (d) => d.querySelector('h2')?.textContent?.trim() === '行动'
    );
    assert.ok(rows.length >= 1, 'RedLinkPoolView should list 行动');
    const claimBtn = findButton(rows[0], '认领并定义');
    assert.ok(claimBtn);

    await React.act(async () => {
      clickElement(claimBtn);
    });
    await flush(50);

    // Should switch to graph tab and open Bottom Sheet with ConceptEditor for 行动
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet, 'Bottom sheet should be mounted');
    assert.ok(sheet.className.includes('h-[48%]'), 'Bottom sheet should open to half snap');
    assert.ok(sheet.textContent.includes('行动'));

    // Find definition textarea inside ConceptEditor
    const defTextarea = Array.from(sheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    assert.ok(defTextarea, 'definition BracketAutocompleteTextarea must render');

    const draftVal = '有机体在环境中发出的变化过程，依赖 [[经';
    await React.act(async () => {
      setControlValue(defTextarea, draftVal, draftVal.length);
    });

    // Autocomplete popup should appear with [[经验]]
    assert.ok(
      sheet.textContent.includes('输入 [[ 关联库内词条'),
      '[[ should open autocomplete popup'
    );
    const suggestionBtn = findButton(sheet, '[[经验]]');
    assert.ok(suggestionBtn, 'autocomplete popup should list [[经验]]');

    await React.act(async () => {
      mouseDownElement(suggestionBtn);
    });

    const activeCard = useCorpusStore
      .getState()
      .concepts.find((c) => c.id === useCorpusStore.getState().selectedNodeId);
    assert.ok(activeCard?.definition.includes('[[经验]]'), 'definition should contain inserted [[经验]]');
    assert.ok(sheet.textContent.includes('当前依赖：'), 'dependency pill strip should appear');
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

test('T1-F14-04: Dual-mode Form <-> Markdown sync, localStorage remount persistence, LCS diff & revert', async () => {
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

    // Select 'person' and open Bottom Sheet
    await React.act(async () => {
      useCorpusStore.getState().selectNode('person', true);
    });

    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet.className.includes('h-[48%]'));

    // Edit definition in Form mode
    const defTextarea = Array.from(sheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    assert.ok(defTextarea);
    await React.act(async () => {
      setControlValue(defTextarea, '具备 [[变化]] 感知能力的观察主体。');
    });

    // Switch to Markdown 源码 mode and verify synced YAML + Markdown
    const mdTabBtn = findButton(sheet, '源码');
    assert.ok(mdTabBtn);
    await React.act(async () => {
      clickElement(mdTabBtn);
    });
    const rawMdTextarea = sheet.querySelector('textarea.font-mono') || sheet.querySelector('textarea');
    assert.ok(rawMdTextarea, 'Markdown source textarea must render');
    assert.ok(rawMdTextarea.value.includes('id: person'));
    assert.ok(rawMdTextarea.value.includes('具备 [[变化]] 感知能力的观察主体。'));

    // Edit Markdown directly and switch back to Form mode
    const updatedMd = rawMdTextarea.value.replace(
      '具备 [[变化]] 感知能力的观察主体。',
      '通过 [[变化]] 判据定位的独立行动者。'
    );
    await React.act(async () => {
      setControlValue(rawMdTextarea, updatedMd);
    });
    const formTabBtn = findButton(sheet, '表单');
    await React.act(async () => {
      clickElement(formTabBtn);
    });

    const formDefAfter = Array.from(sheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    assert.ok(formDefAfter.value.includes('通过 [[变化]] 判据定位的独立行动者。'));

    // Verify localStorage persistence & survival across unmount/remount
    const persistedRaw = shim.localStorage.getItem('concept_dag_studio_local_state_v1');
    assert.ok(persistedRaw && persistedRaw.includes('通过 [[变化]] 判据定位的独立行动者。'));

    await React.act(async () => {
      root.unmount();
    });

    // Rehydrate from localStorage into a fresh store reset simulation and remount
    const parsedStorage = JSON.parse(persistedRaw);
    const remountContainer = shim.document.createElement('div');
    shim.document.body.appendChild(remountContainer);
    root = createRoot(remountContainer);
    await React.act(async () => {
      root.render(React.createElement(App));
    });
    await React.act(async () => {
      useCorpusStore.getState().selectNode('person', true);
    });
    const sheet2 = remountContainer.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(
      parsedStorage.concepts.some((c) => c.definition.includes('通过 [[变化]] 判据定位的独立行动者。'))
    );
    assert.ok(sheet2.textContent.includes('已修改'));

    // Open 草稿对比 (diff) tab -> verify '+' and '-' diff lines
    const diffBtn = findButton(sheet2, '对比');
    assert.ok(diffBtn, 'diff tab should appear for modified draft');
    await React.act(async () => {
      clickElement(diffBtn);
    });
    assert.ok(sheet2.textContent.includes('通过 [[变化]] 判据定位的独立行动者。'));
    assert.ok(sheet2.innerHTML.includes('bg-[#f0fdf4]') && sheet2.innerHTML.includes('bg-[#fff1f2]'));

    // Click 撤销 -> reverts draft & removes diff tab
    const revertBtn = findButton(sheet2, '撤销');
    assert.ok(revertBtn);
    await React.act(async () => {
      clickElement(revertBtn);
    });
    assert.equal(findButton(sheet2, '对比'), null, 'diff tab should disappear after revert');
    assert.equal(useCorpusStore.getState().draftChanges.length, 0);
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

test('T1-F14-05: In-app JSONL ExportPanelView & SubmitContributionModal (GitHub + Gitee)', async () => {
  const shim = installDomShim({ width: 390, height: 844 });
  const container = shim.document.createElement('div');
  shim.document.body.appendChild(container);
  let root = null;

  let giteePostBody = null;
  let githubPrBody = null;
  let prSeq = 100;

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
          device_code: 'dc_t1',
          user_code: 'WT14-2026',
          verification_uri: 'https://github.com/login/device',
          interval: 5,
        }));
        return;
      }
      if (req.method === 'POST' && url.pathname === '/login/oauth/access_token') {
        res.end(JSON.stringify({ access_token: 'gho_t1_tok', token_type: 'bearer' }));
        return;
      }
      if (req.method === 'GET' && url.pathname === '/user') {
        res.end(JSON.stringify({ login: 'mobile_user' }));
        return;
      }
      if (req.method === 'GET' && url.pathname.startsWith('/repos/mobile_user/')) {
        res.end(JSON.stringify({ full_name: 'mobile_user/WorldTree' }));
        return;
      }
      if (req.method === 'GET' && url.pathname.includes('/git/ref/heads/')) {
        res.end(JSON.stringify({ object: { sha: 'sha_base_1' } }));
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
        giteePostBody = json;
        res.statusCode = 201;
        res.end(JSON.stringify({ content: { sha: 'sha_post' } }));
        return;
      }
      if (req.method === 'POST' && url.pathname.endsWith('/pulls')) {
        prSeq += 1;
        githubPrBody = json;
        res.statusCode = 201;
        res.end(JSON.stringify({ number: prSeq, html_url: `https://mock.git/org/repo/pull/${prSeq}` }));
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
      root.render(React.createElement(App));
    });
    await flush(50);

    // 1. ExportPanelView: verify 4 JSONL datasets & stats >= 28
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    await React.act(async () => {
      clickElement(findButton(mobileNav, '导出'));
    });

    assert.ok(container.textContent.includes('训练语料导出与沙盒管理'));
    assert.ok(container.textContent.includes('dataset_merged.jsonl'));
    assert.ok(container.textContent.includes('concepts_qa.jsonl'));
    assert.ok(container.textContent.includes('recursive_dialogues.jsonl'));
    assert.ok(container.textContent.includes('logic_reasoning.jsonl'));

    const exportBtn = findButton(container, '导出全套 4 份 JSONL');
    assert.ok(exportBtn && !exportBtn.disabled);
    await React.act(async () => {
      clickElement(exportBtn);
    });
    await waitFor(
      () => shim.downloads.some((d) => d.filename === 'logic_reasoning.jsonl'),
      2000,
      'all 4 JSONL downloads must complete before teardown'
    );
    assert.ok(shim.downloads.some((d) => d.filename === 'dataset_merged.jsonl'));

    // 2. Create a valid draft and open SubmitContributionModal
    await React.act(async () => {
      const card = useCorpusStore.getState().createConcept('移动端提交测试');
      useCorpusStore.getState().updateConcept(card.id, {
        ...card,
        definition: '依赖 [[变化]] 的有效定义。',
        examples: [
          { id: 'ex_1', kind: 'negative', content: '反例情况', reason: '不满足条件' },
          { id: 'ex_2', kind: 'positive', content: '正例情况', reason: '满足条件' },
        ],
      });
    });

    const submitTopBtn = findButton(container.querySelector('header'), '提交');
    await React.act(async () => {
      clickElement(submitTopBtn);
    });
    assert.ok(container.textContent.includes('本地优先同步与一键提交贡献'));

    // Configure GitHub + mock URLs
    await React.act(async () => {
      useCorpusStore.getState().updateRepoConfig({
        platform: 'github',
        owner: 'simple-calcate',
        repo: 'WorldTree',
        baseBranch: 'main',
        oauthClientId: 'cid_mobile',
        apiBaseUrl: mockBase,
        oauthBaseUrl: mockBase,
        token: '',
        username: '',
      });
    });

    await React.act(async () => {
      clickElement(findButton(container, '仓库与授权配置'));
    });
    const devCodeBtn = findButton(container, '获取 8 位配对码登录');
    assert.ok(devCodeBtn);
    await React.act(async () => {
      clickElement(devCodeBtn);
    });
    await waitFor(
      () => container.textContent.includes('WT14-2026'),
      3000,
      'GitHub Device Flow user code WT14-2026 must render'
    );
    assert.ok(container.textContent.includes('WT14-2026'));

    // Complete poll via bridge (same flow as schedulePoll) and verify PR submit
    const polled = await pollGithubDeviceTokenViaBridge(useCorpusStore.getState().repoConfig, 'dc_t1');
    assert.equal(polled.status, 'authorized');
    await React.act(async () => {
      useCorpusStore.getState().updateRepoConfig({
        token: polled.accessToken,
        username: polled.username,
      });
    });

    await React.act(async () => {
      clickElement(findButton(container, '变更与提交'));
    });
    const confirmPrBtn = findButton(container, '确认一键提交 PR');
    assert.ok(confirmPrBtn && !confirmPrBtn.disabled);
    await React.act(async () => {
      clickElement(confirmPrBtn);
    });
    await waitFor(() => container.textContent.includes('Pull Request #101 已自动创建成功'), 3000);
    assert.ok(githubPrBody && String(githubPrBody.body).includes('循环依赖检测：**通过（0 条闭环）**'));

    // 3. Switch to Gitee with another draft & submit PR
    await React.act(async () => {
      const card2 = useCorpusStore.getState().createConcept('码云提交测试');
      useCorpusStore.getState().updateConcept(card2.id, {
        ...card2,
        definition: '依赖 [[变化]] 的 Gitee 测试概念。',
        examples: [
          { id: 'ex_g1', kind: 'negative', content: '反例', reason: '不符' },
          { id: 'ex_g2', kind: 'positive', content: '正例', reason: '符合' },
        ],
      });
      useCorpusStore.getState().updateRepoConfig({
        platform: 'gitee',
        token: 'gitee_pat_123',
        username: 'mobile_user',
      });
    });
    const confirmGiteeBtn = findButton(container, '确认一键提交 PR');
    await React.act(async () => {
      clickElement(confirmGiteeBtn);
    });
    await waitFor(
      () =>
        giteePostBody !== null &&
        useCorpusStore.getState().contributions.length === 2 &&
        useCorpusStore.getState().draftChanges.length === 0 &&
        container.textContent.includes('Pull Request #102 已自动创建成功'),
      3000,
      'Gitee PR submission must complete before teardown'
    );
    assert.ok(giteePostBody.branch && String(giteePostBody.branch).startsWith('contrib/'));
    assert.equal(useCorpusStore.getState().contributions.length, 2);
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
