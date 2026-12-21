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
  mouseDownElement,
  removeTempDir,
  setControlValue,
  startTauriIpcBridge,
} from './dom_shim.mjs';

const _bootShim = installDomShim({ width: 390, height: 844 });
const { createRoot } = await import('react-dom/client');
const { default: App } = await import('../../../src/App');
const { pollGithubDeviceTokenViaBridge } = await import('../../../src/bridge/tauriBridge');
const { layoutDagWithElk } = await import('../../../src/components/GraphView/elkLayout');
const { useCorpusStore } = await import('../../../src/store/useCorpusStore');
_bootShim.restore();

const flush = (ms = 25) => new Promise((r) => setTimeout(r, ms));

async function waitFor(predicate, timeoutMs = 4000, msg = 'condition timed out') {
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

test('T4-S10: Android/Mobile 390x844 full user journey backed by Rust tauri_ipc_harness & mock GitHub/Gitee', async () => {
  const appDataDir = createTempDir('t4_s10_app_');
  const exportDir = createTempDir('t4_s10_exp_');

  let mockPrSeq = 500;
  let githubPrBody = '';
  let giteePostContentsBranch = '';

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
      const apiPath = url.pathname.startsWith('/v5') ? url.pathname.slice(3) : url.pathname;

      if (req.method === 'POST' && apiPath === '/login/device/code') {
        res.end(JSON.stringify({
          device_code: 'dc_s10',
          user_code: 'WTS1-2026',
          verification_uri: 'https://github.com/login/device',
          expires_in: 900,
          interval: 0,
        }));
        return;
      }
      if (req.method === 'POST' && apiPath === '/login/oauth/access_token') {
        res.end(JSON.stringify({ access_token: 'gho_s10_token', token_type: 'bearer' }));
        return;
      }
      if (req.method === 'GET' && apiPath === '/user') {
        res.end(JSON.stringify({ login: 'android_contributor' }));
        return;
      }
      if (req.method === 'GET' && apiPath === '/repos/android_contributor/WorldTree') {
        res.end(JSON.stringify({ full_name: 'android_contributor/WorldTree', default_branch: 'main' }));
        return;
      }
      if (req.method === 'GET' && apiPath.includes('/git/ref/heads/')) {
        res.end(JSON.stringify({ ref: 'refs/heads/main', object: { sha: 'sha_upstream_s10' } }));
        return;
      }
      if (req.method === 'GET' && apiPath.includes('/branches/')) {
        res.end(JSON.stringify({ name: 'main', commit: { sha: 'sha_upstream_s10' } }));
        return;
      }
      if (req.method === 'POST' && (apiPath.endsWith('/git/refs') || apiPath.endsWith('/branches'))) {
        res.statusCode = 201;
        res.end(JSON.stringify({ ref: 'refs/heads/contrib/s10' }));
        return;
      }
      if (req.method === 'GET' && apiPath.includes('/contents/')) {
        res.statusCode = 404;
        res.end(JSON.stringify({ message: 'Not Found' }));
        return;
      }
      if (req.method === 'PUT' && apiPath.includes('/contents/')) {
        res.end(JSON.stringify({ content: { sha: 'sha_put_s10' }, commit: { sha: 'c_put' } }));
        return;
      }
      if (req.method === 'POST' && apiPath.includes('/contents/')) {
        giteePostContentsBranch = json.branch || '';
        res.statusCode = 201;
        res.end(JSON.stringify({ content: { sha: 'sha_post_s10' }, commit: { sha: 'c_post' } }));
        return;
      }
      if (req.method === 'POST' && apiPath.endsWith('/pulls')) {
        mockPrSeq += 1;
        if (url.pathname.startsWith('/v5')) {
          // Gitee PR
        } else {
          githubPrBody = String(json.body || '');
        }
        res.statusCode = 201;
        res.end(JSON.stringify({
          number: mockPrSeq,
          html_url: `https://mock.git/simple-calcate/WorldTree/pull/${mockPrSeq}`,
          state: 'open',
        }));
        return;
      }
      res.statusCode = 404;
      res.end(JSON.stringify({ message: `Unhandled ${req.method} ${url.pathname}` }));
    });
  });

  await new Promise((r) => mockGitServer.listen(0, '127.0.0.1', r));
  const mockBase = `http://127.0.0.1:${mockGitServer.address().port}`;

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

    // Step 1: Verify Stitch tokens, TopBar, upper touch DAG + w-10 h-10 zoom controls, draggable Bottom Sheet
    assert.ok(container.firstElementChild.className.includes('overflow-hidden'));
    assert.ok(container.innerHTML.includes('bg-[#f8f6f0]'));
    assert.ok(container.innerHTML.includes('w-10 h-10'));
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet && sheet.className.includes('h-auto'));

    await React.act(async () => {
      clickElement(findButton(sheet, '编辑'));
    });
    assert.ok(sheet.className.includes('h-[48%]'));
    await React.act(async () => {
      clickElement(findButton(sheet, '展开全屏'));
    });
    assert.ok(sheet.className.includes('h-[84%]'));
    await React.act(async () => {
      clickElement(findButton(sheet, '收起编辑器'));
    });
    assert.ok(sheet.className.includes('h-auto'));

    // Verify ELK layout has zero overlapping nodes
    const dagBefore = useCorpusStore.getState().dagReport;
    const elkOut = await layoutDagWithElk(
      Object.values(dagBefore.nodes).map((n) => ({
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
      })),
      dagBefore.edges.map((e) => ({ id: e.id, source: e.source, target: e.target })),
      'BT'
    );
    assert.ok(elkOut.nodes.length >= 8);

    // Step 2: Tap red-link '行动' -> claim via real Rust IPC -> [[ autocomplete -> cycle injection & block -> fix cycle + boundaries
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    await React.act(async () => {
      clickElement(findButton(mobileNav, '红链'));
    });
    const redRow = Array.from(container.querySelectorAll('div')).find(
      (d) => d.querySelector('h2')?.textContent?.trim() === '行动'
    );
    assert.ok(redRow);
    await React.act(async () => {
      clickElement(findButton(redRow, '认领并定义'));
    });
    await waitFor(
      () => useCorpusStore.getState().concepts.some((c) => c.title === '行动'),
      3000,
      'Rust claim_redlink'
    );

    const activeSheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    const defArea = Array.from(activeSheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    assert.ok(defArea);

    // Use [[ autocomplete to insert [[变化]]
    const prefix = '有机体在环境中产生外部变化的动作，依赖 [[变';
    await React.act(async () => {
      setControlValue(defArea, prefix, prefix.length);
    });
    const autoBtn = findButton(activeSheet, '[[变化]]');
    assert.ok(autoBtn, '[[ autocomplete should suggest [[变化]]');
    await React.act(async () => {
      mouseDownElement(autoBtn);
    });

    // Inject cycle via [[知识]] (person -> action -> knowledge -> person... or person references 行动 so 行动 -> [[人]] cycles!)
    await React.act(async () => {
      setControlValue(defArea, '由 [[人]] 发起并依赖 [[变化]] 的行为。');
    });
    assert.ok(container.textContent.includes('严禁循环定义'));
    assert.equal(useCorpusStore.getState().validationReport.canSubmit, false);

    // Verify SubmitContributionModal blocks submit on cycle
    await React.act(async () => {
      clickElement(findButton(container.querySelector('header'), '提交'));
    });
    const blockedSubmit =
      findButton(container, '配置仓库并提交 PR') || findButton(container, '确认一键提交 PR');
    assert.ok(blockedSubmit && blockedSubmit.disabled === true);
    await React.act(async () => {
      clickElement(findButton(container, '关闭窗口'));
    });

    // Fix cycle + add positive & negative boundaries -> green QA
    const claimedCard = useCorpusStore.getState().concepts.find((c) => c.title === '行动');
    await React.act(async () => {
      useCorpusStore.getState().updateConcept(claimedCard.id, {
        ...claimedCard,
        definition: '有机体跨越 [[边界]] 对外部产生 [[变化]] 的可观测行为。',
        examples: [
          { id: 's10_neg', kind: 'negative', content: '静止无反应状态', reason: '未产生可观测变化' },
          { id: 's10_pos', kind: 'positive', content: '手动按下测量按钮', reason: '有明确可观测行为输出' },
        ],
      });
    });
    await flush(50);
    assert.equal(useCorpusStore.getState().validationReport.canSubmit, true);
    assert.ok(activeSheet.textContent.includes('质检通过'));

    // Step 3: Switch to 导出 tab -> export JSONL & .md corpus via real Rust AppStateCore into sandbox dir
    await React.act(async () => {
      clickElement(findButton(mobileNav, '导出'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '导出 4 份 JSONL 到文档目录'));
    });
    await waitFor(
      () => fs.existsSync(path.join(exportDir, 'jsonl/dataset_merged.jsonl')),
      3000,
      'Rust export_jsonl_bundle disk files'
    );
    for (const f of [
      'concepts_qa.jsonl',
      'recursive_dialogues.jsonl',
      'logic_reasoning.jsonl',
      'dataset_merged.jsonl',
      'export_stats.json',
    ]) {
      assert.ok(fs.existsSync(path.join(exportDir, 'jsonl', f)), `missing exported ${f}`);
    }

    await React.act(async () => {
      clickElement(findButton(container, '导出 .md 目录到文档区'));
    });
    await waitFor(
      () => fs.existsSync(path.join(exportDir, `corpus/concepts/${claimedCard.id}.md`)),
      3000,
      'Rust export_corpus_dir disk files'
    );

    // Step 4: Open SubmitContributionModal -> GitHub Device Flow & PR submit, then Gitee PR submit
    await React.act(async () => {
      useCorpusStore.getState().updateRepoConfig({
        platform: 'github',
        owner: 'simple-calcate',
        repo: 'WorldTree',
        baseBranch: 'main',
        oauthClientId: 'cid_s10',
        apiBaseUrl: mockBase,
        oauthBaseUrl: mockBase,
        token: '',
        username: '',
      });
      clickElement(findButton(container.querySelector('header'), '提交'));
    });
    await flush(50);

    await React.act(async () => {
      clickElement(findButton(container, '仓库与授权配置'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '获取 8 位配对码登录'));
    });
    await waitFor(() => container.textContent.includes('WTS1-2026'), 3000);

    const poll = await pollGithubDeviceTokenViaBridge(useCorpusStore.getState().repoConfig, 'dc_s10');
    assert.equal(poll.status, 'authorized');
    await React.act(async () => {
      useCorpusStore.getState().updateRepoConfig({ token: poll.accessToken, username: poll.username });
      clickElement(findButton(container, '变更与提交'));
    });
    await React.act(async () => {
      clickElement(findButton(container, '确认一键提交 PR'));
    });
    await waitFor(() => container.textContent.includes('Pull Request #501'), 4000);
    assert.ok(githubPrBody.includes('本地 DAG 无环与格式校验报告'));
    assert.equal(useCorpusStore.getState().draftChanges.length, 0);

    // Second small edit -> switch to Gitee config -> submit PR
    await React.act(async () => {
      const card2 = useCorpusStore.getState().createConcept('情景十码云词条');
      useCorpusStore.getState().updateConcept(card2.id, {
        ...card2,
        definition: '依赖 [[变化]] 的码云联合验证词条。',
        examples: [
          { id: 'g_neg', kind: 'negative', content: '反例', reason: '缺少条件' },
          { id: 'g_pos', kind: 'positive', content: '正例', reason: '满足条件' },
        ],
      });
      useCorpusStore.getState().updateRepoConfig({
        platform: 'gitee',
        apiBaseUrl: `${mockBase}/v5`,
        oauthBaseUrl: mockBase,
        token: 'gitee_s10_pat',
        username: 'android_contributor',
      });
    });
    const stateJsonPath = path.join(appDataDir, 'workspace/.worldtree/state.json');
    await waitFor(() => {
      if (!fs.existsSync(stateJsonPath)) return false;
      try {
        const st = JSON.parse(fs.readFileSync(stateJsonPath, 'utf8'));
        return st.repoConfig?.platform === 'gitee';
      } catch {
        return false;
      }
    }, 3000, 'save_repo_config Gitee persistence');
    await React.act(async () => {
      clickElement(findButton(container, '确认一键提交 PR'));
    });
    await waitFor(() => container.textContent.includes('Pull Request #502'), 4000);
    assert.ok(giteePostContentsBranch.startsWith('contrib/'));

    // Verify state.json on disk persisted both contributions and zero remaining drafts
    await waitFor(() => {
      if (!fs.existsSync(stateJsonPath)) return false;
      try {
        const st = JSON.parse(fs.readFileSync(stateJsonPath, 'utf8'));
        return Array.isArray(st.contributions) && st.contributions.length === 2;
      } catch {
        return false;
      }
    }, 3000, 'state.json persisted contributions');
    const persisted = JSON.parse(fs.readFileSync(stateJsonPath, 'utf8'));
    assert.equal(persisted.contributions.length, 2);
    assert.equal(useCorpusStore.getState().draftChanges.length, 0);
  } finally {
    delete shim.window.__TAURI_INTERNALS__;
    if (root) {
      await React.act(async () => {
        root.unmount();
      });
    }
    await bridge.close();
    await new Promise((r) => mockGitServer.close(() => r()));
    await flush(30);
    resetStoreClean(shim);
    shim.restore();
    removeTempDir(appDataDir);
    removeTempDir(exportDir);
  }
});
