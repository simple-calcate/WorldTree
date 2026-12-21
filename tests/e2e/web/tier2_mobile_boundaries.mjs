import assert from 'node:assert/strict';
import { test } from 'node:test';
import React from 'react';
import {
  clickElement,
  findButton,
  installDomShim,
  setControlValue,
} from './dom_shim.mjs';

const _bootShim = installDomShim({ width: 390, height: 844 });
const { createRoot } = await import('react-dom/client');
const { default: App } = await import('../../../src/App');
const { loadWorkspaceFromTauriOrServerSeed } = await import('../../../src/bridge/tauriBridge');
const { useCorpusStore } = await import('../../../src/store/useCorpusStore');
_bootShim.restore();

const flush = (ms = 25) => new Promise((r) => setTimeout(r, ms));

function resetStoreClean(shim) {
  shim.localStorage.clear();
  useCorpusStore.getState().resetToSeedCorpus();
  useCorpusStore.getState().setActiveTab('graph');
  useCorpusStore.getState().setMobileSheetOpen(false);
  useCorpusStore.getState().setSubmitModalOpen(false);
  useCorpusStore.getState().clearBridgeError();
}

function assertMobileLayoutContracts(container, label) {
  const appShell = container.firstElementChild;
  assert.ok(appShell, `${label}: app shell missing`);
  assert.ok(
    appShell.className.includes('overflow-hidden') && appShell.className.includes('max-w-full'),
    `${label}: root shell must enforce overflow-hidden & max-w-full`
  );
  assert.ok(
    container.innerHTML.includes('#1b365d') && container.innerHTML.includes('#f9f9ff'),
    `${label}: missing Stitch archival tokens`
  );
}

test('T2-F14-01: 390x844 layout & Stitch token contract across every view & sheet snap', async () => {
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
    await flush(60);

    // 1. Graph peek / half / full + cycle banner
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    assert.ok(sheet.className.includes('h-auto'));
    assertMobileLayoutContracts(container, 'graph-peek');
    assert.ok(container.innerHTML.includes('min-h-[120px]'), 'canvas must reserve min-h-[120px] in peek');
    assert.ok(container.innerHTML.includes('w-10 h-10'), 'zoom HUD must use 40x40 touch targets');

    await React.act(async () => {
      clickElement(findButton(sheet, '编辑'));
    });
    assert.ok(sheet.className.includes('h-[48%]'));
    assertMobileLayoutContracts(container, 'graph-half');

    await React.act(async () => {
      clickElement(findButton(sheet, '展开全屏'));
    });
    assert.ok(sheet.className.includes('h-[84%]'));
    assert.ok(container.innerHTML.includes('min-h-0'), 'full snap keeps min-h-0 flex contract');
    assertMobileLayoutContracts(container, 'graph-full');

    // 2. Redlinks, Logic, Chat, Export tabs
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    for (const tabLabel of ['红链', '推理', '助手', '导出']) {
      await React.act(async () => {
        clickElement(findButton(mobileNav, tabLabel));
      });
      assertMobileLayoutContracts(container, `tab-${tabLabel}`);
    }

    // 3. SubmitContributionModal at 390x844
    await React.act(async () => {
      clickElement(findButton(container.querySelector('header'), '提交'));
    });
    assert.ok(container.innerHTML.includes('rounded-[8px]'), 'modal uses 8px overlay radius');
    assert.ok(container.innerHTML.includes('overflow-x-auto'), 'modal tabs horizontally scrollable on 390px');
    assertMobileLayoutContracts(container, 'submit-modal');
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

test('T2-F14-02: Cyclic [[ input disables submit with Chinese cycle path & ID collision shows role=alert', async () => {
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

    // Select 'experience' (经验) which is referenced by 'knowledge' (知识), inject [[知识]] -> cycle!
    await React.act(async () => {
      useCorpusStore.getState().selectNode('experience', true);
    });

    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    const defTextarea = Array.from(sheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    assert.ok(defTextarea);

    await React.act(async () => {
      setControlValue(defTextarea, '由 [[知识]] 直接主导的 [[变化]] 体验。');
    });

    assert.ok(container.textContent.includes('严禁循环定义'));
    assert.ok(container.textContent.includes('闭环'));
    assert.ok(sheet.textContent.includes('检测到循环定义闭环'));

    // Open SubmitContributionModal -> submit button must be disabled & block message displayed
    await React.act(async () => {
      clickElement(findButton(container.querySelector('header'), '提交'));
    });
    assert.ok(container.textContent.includes('提交已阻止'));
    const confirmBtn = findButton(container, '配置仓库并提交 PR') || findButton(container, '确认一键提交 PR');
    assert.ok(confirmBtn && confirmBtn.disabled === true, 'submit button must be disabled on cycle');

    await React.act(async () => {
      clickElement(findButton(container, '关闭窗口'));
    });

    // Test colliding ID rename in Form mode (blur) & Markdown mode -> role="alert" without clobbering
    const idInput = Array.from(sheet.querySelectorAll('input')).find((i) =>
      (i.getAttribute('placeholder') || '').includes('knowledge')
    );
    assert.ok(idInput);
    const knowledgeTitleBefore = useCorpusStore.getState().concepts.find((c) => c.id === 'knowledge')?.title;

    await React.act(async () => {
      setControlValue(idInput, 'knowledge');
    });
    await React.act(async () => {
      idInput.dispatchEvent(new globalThis.FocusEvent('focusout', { bubbles: true }));
    });
    const alertBox = sheet.querySelector('[role="alert"]');
    assert.ok(alertBox && alertBox.textContent.includes('已存在 ID 为「knowledge」'));
    assert.equal(useCorpusStore.getState().concepts.find((c) => c.id === 'knowledge')?.title, knowledgeTitleBefore);

    // Markdown mode collision check
    await React.act(async () => {
      clickElement(findButton(sheet, '源码'));
    });
    const mdArea = sheet.querySelector('textarea.font-mono') || sheet.querySelector('textarea');
    await React.act(async () => {
      setControlValue(mdArea, mdArea.value.replace('id: experience', 'id: knowledge'));
    });
    const mdAlert = sheet.querySelector('[role="alert"]');
    assert.ok(mdAlert && mdAlert.textContent.includes('暂保留原 ID「experience」'));
    assert.equal(useCorpusStore.getState().concepts.filter((c) => c.id === 'knowledge').length, 1);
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

test('T2-F14-03: Malformed localStorage / empty Tauri payload recovers cleanly & IPC error shows dismissible role=alert', async () => {
  const shim = installDomShim({ width: 390, height: 844 });
  const container = shim.document.createElement('div');
  shim.document.body.appendChild(container);
  let root = null;

  try {
    // 1. Malformed localStorage payloads -> store stays valid with seed corpus
    for (const badRaw of ['{invalid json', JSON.stringify({ concepts: 'bad' }), '{}']) {
      shim.localStorage.setItem('concept_dag_studio_local_state_v1', badRaw);
      useCorpusStore.getState().resetToSeedCorpus();
      assert.equal(useCorpusStore.getState().concepts.length, 8);
    }

    // 2. Empty {} Tauri load_workspace_state -> returns null and App renders cleanly
    shim.window.__TAURI_INTERNALS__ = {
      invoke: async (cmd) => {
        if (cmd === 'load_workspace_state') return {};
        if (cmd === 'save_concept_card') throw '后端拒绝：卡片 ID 非法';
        return {};
      },
    };
    const loaded = await loadWorkspaceFromTauriOrServerSeed();
    assert.equal(loaded, null, 'empty {} Tauri payload must return null');

    root = createRoot(container);
    await React.act(async () => {
      root.render(React.createElement(App));
    });
    await flush(50);

    // 3. Tauri IPC save rejection -> rollback & dismissible role="alert" banner in <App />
    const target = useCorpusStore.getState().concepts[0];
    await React.act(async () => {
      useCorpusStore.getState().updateConcept(target.id, { ...target, definition: '触发失败改动' });
    });
    await flush(40);

    const appAlert = container.querySelector('[role="alert"]');
    assert.ok(appAlert && appAlert.textContent.includes('后端拒绝：卡片 ID 非法'));
    const dismissBtn = findButton(container, '关闭同步错误提示');
    assert.ok(dismissBtn);
    await React.act(async () => {
      clickElement(dismissBtn);
    });
    assert.equal(container.querySelector('[role="alert"]'), null);
  } finally {
    delete shim.window.__TAURI_INTERNALS__;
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

test('T2-F14-04: SubmitContributionModal GitHub <-> Gitee auth switch & zero-draft gate', async () => {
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
    await flush(40);

    // Open modal with 0 draft changes -> submit disabled
    await React.act(async () => {
      clickElement(findButton(container.querySelector('header'), '提交'));
    });
    assert.ok(container.textContent.includes('当前没有未提交的本地草稿变更'));
    const submitZeroBtn =
      findButton(container, '配置仓库并提交 PR') || findButton(container, '确认一键提交 PR');
    assert.ok(submitZeroBtn && submitZeroBtn.disabled === true, 'submit must be disabled with 0 drafts');

    // Switch to 仓库与授权配置 and toggle GitHub <-> Gitee
    await React.act(async () => {
      clickElement(findButton(container, '仓库与授权配置'));
    });
    assert.ok(findButton(container, '获取 8 位配对码登录'), 'GitHub mode shows Device Flow CTA');

    await React.act(async () => {
      clickElement(findButton(container, 'Gitee (码云)'));
    });
    assert.equal(findButton(container, '获取 8 位配对码登录'), null, 'Gitee mode must hide GitHub Device Flow CTA');
    assert.ok(container.textContent.includes('不支持 RFC 8628 设备配对码'));
    assert.ok(findButton(container, '打开 Gitee 授权页'));
    assert.ok(findButton(container, '换取授权令牌'));

    await React.act(async () => {
      clickElement(findButton(container, 'GitHub'));
    });
    assert.ok(findButton(container, '获取 8 位配对码登录'), 'Switching back restores GitHub Device Flow');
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

test('T2-F14-05: Boundary states in RedLinkPoolView, LogicLibraryView, and BracketAutocompleteTextarea', async () => {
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

    // 1. BracketAutocompleteTextarea: single '[' does NOT open popup; '[[不存在词条' shows empty hint
    await React.act(async () => {
      useCorpusStore.getState().selectNode('person', true);
    });
    const sheet = container.querySelector('section[aria-label="移动端概念编辑器抽屉"]');
    const defArea = Array.from(sheet.querySelectorAll('textarea')).find((t) =>
      (t.getAttribute('placeholder') || '').includes('[[人]]')
    );
    await React.act(async () => {
      setControlValue(defArea, '测试单括号 [ 不应弹窗');
    });
    assert.equal(sheet.textContent.includes('输入 [[ 关联库内词条'), false);

    const noMatchStr = '测试 [[不存在词条xyz';
    await React.act(async () => {
      setControlValue(defArea, noMatchStr, noMatchStr.length);
    });
    assert.ok(sheet.textContent.includes('未匹配到已有词条'));
    assert.ok(findButton(sheet, '插入 [[不存在词条xyz]]'));

    // Revert so redlinks return to baseline
    await React.act(async () => {
      useCorpusStore.getState().revertConceptDraft('person');
    });

    // 2. RedLinkPoolView empty search & 0 redlinks state
    const mobileNav = container.querySelector('nav[aria-label="移动端工作区导航"]');
    await React.act(async () => {
      clickElement(findButton(mobileNav, '红链'));
    });
    const searchInput = container.querySelector('input[placeholder*="搜索红链词条"]');
    assert.ok(searchInput);
    await React.act(async () => {
      setControlValue(searchInput, '绝对不存在的词条999');
    });
    assert.ok(container.textContent.includes('未找到匹配的红链词条'));

    // Clear all redlinks -> 0 redlinks message
    await React.act(async () => {
      setControlValue(searchInput, '');
      const remaining = [...useCorpusStore.getState().dagReport.redLinks];
      for (const rl of remaining) {
        useCorpusStore.getState().claimRedLink(rl.term);
      }
      useCorpusStore.getState().setActiveTab('redlinks');
    });
    assert.ok(container.textContent.includes('当前语料库已无未定义的红链词条'));

    // 3. LogicLibraryView empty filtered category state
    await React.act(async () => {
      clickElement(findButton(mobileNav, '推理'));
    });
    // Delete all logic cards and confirm empty state renders cleanly
    await React.act(async () => {
      const ids = useCorpusStore.getState().logicCards.map((l) => l.id);
      for (const id of ids) useCorpusStore.getState().deleteLogicCard(id);
    });
    assert.ok(container.textContent.includes('暂无选中的逻辑推理卡片'));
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
