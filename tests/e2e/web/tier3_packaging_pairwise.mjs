import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import {
  SEED_CORPUS_DIR,
  assertExecutable,
  formatCorpusCiPrReport,
  loadYaml,
  readRepoFile,
  runCmd,
  runCorpusCiCommands,
  stageCorpusWithFixture,
  validateJsonlMessagesFile,
  withTempDir,
} from './packaging_helpers.mjs';

describe('Tier 3 — Packaging & CI Pairwise (F15–F17)', { concurrency: 1 }, () => {
  test('T3-17 (F15 + F8): staged Linux release worldtree-cli validates & exports clean temp workspace', async () => {
    await withTempDir((tmpDir) => {
      const stageOut = path.join(tmpDir, 'app_out');
      const wsDir = path.join(tmpDir, 'ws');
      const exportDir = path.join(tmpDir, 'export');

      const appRes = runCmd('bash', ['packaging/linux/build-appimage.sh', '--out-dir', stageOut]);
      assert.equal(appRes.status, 0, `build-appimage.sh failed: ${appRes.stderr}`);

      const appDir = path.join(stageOut, 'WorldTree.AppDir');
      const stagedCli = path.join(appDir, 'usr/bin/worldtree-cli');
      const appRun = path.join(appDir, 'AppRun');
      assertExecutable(stagedCli);
      assertExecutable(appRun);

      fs.cpSync(SEED_CORPUS_DIR, wsDir, { recursive: true });

      const valRes = runCmd(stagedCli, ['validate', '--root', wsDir]);
      assert.equal(valRes.status, 0, `staged worldtree-cli validate failed: ${valRes.stderr}`);

      const statsRes = runCmd(appRun, ['--cli', 'stats', '--root', wsDir, '--json']);
      assert.equal(statsRes.status, 0, `AppRun --cli stats failed: ${statsRes.stderr}`);
      const stats = JSON.parse(statsRes.stdout);
      assert.equal(stats.totalConcepts, 8);
      assert.equal(stats.totalLogicCards, 3);
      assert.ok(stats.mergedSamples >= 28);

      const expRes = runCmd(appRun, ['--cli', 'export', '--root', wsDir, '--out', exportDir]);
      assert.equal(expRes.status, 0, `AppRun --cli export failed: ${expRes.stderr}`);

      const qa = validateJsonlMessagesFile(path.join(exportDir, 'concepts_qa.jsonl'), 1);
      const dlg = validateJsonlMessagesFile(path.join(exportDir, 'recursive_dialogues.jsonl'), 1);
      const logic = validateJsonlMessagesFile(path.join(exportDir, 'logic_reasoning.jsonl'), 1);
      const merged = validateJsonlMessagesFile(path.join(exportDir, 'dataset_merged.jsonl'), stats.mergedSamples);

      const exportStats = JSON.parse(fs.readFileSync(path.join(exportDir, 'export_stats.json'), 'utf8'));
      assert.equal(exportStats.qaSamples, qa);
      assert.equal(exportStats.dialogueSamples, dlg);
      assert.equal(exportStats.logicSamples, logic);
      assert.equal(exportStats.mergedSamples, merged);
    });
  });

  test('T3-18 (F15 + F9): staged Linux release worldtree-desktop passes linkage & --check workspace verification', async () => {
    await withTempDir((tmpDir) => {
      const debOut = path.join(tmpDir, 'deb_out');
      const appOut = path.join(tmpDir, 'app_out');
      const extractDir = path.join(tmpDir, 'extract');
      const wsDir = path.join(tmpDir, 'ws');
      const cfgPath = path.join(tmpDir, 'cfg.json');

      const debRes = runCmd('bash', ['packaging/linux/build-deb.sh', '--out-dir', debOut]);
      assert.equal(debRes.status, 0, `build-deb.sh failed: ${debRes.stderr}`);
      const appRes = runCmd('bash', ['packaging/linux/build-appimage.sh', '--out-dir', appOut]);
      assert.equal(appRes.status, 0, `build-appimage.sh failed: ${appRes.stderr}`);
      assert.ok(fs.existsSync(path.join(appOut, 'WorldTree.AppDir/usr/bin/worldtree-desktop')));

      fs.mkdirSync(extractDir, { recursive: true });
      const debFile = path.join(debOut, 'worldtree-desktop_0.1.0_amd64.deb');
      assert.equal(runCmd('ar', ['x', debFile], { cwd: extractDir }).status, 0);
      assert.equal(
        runCmd('tar', ['-xzf', path.join(extractDir, 'data.tar.gz'), './usr/bin/worldtree-desktop'], {
          cwd: extractDir,
        }).status,
        0
      );

      const extractedDesktop = path.join(extractDir, 'usr/bin/worldtree-desktop');
      assertExecutable(extractedDesktop);

      const lddRes = runCmd('ldd', [extractedDesktop]);
      assert.equal(lddRes.status, 0, `ldd failed on extracted binary: ${lddRes.stderr}`);
      assert.ok(!lddRes.stdout.includes('not found'), `Missing shared lib:\n${lddRes.stdout}`);

      fs.cpSync(SEED_CORPUS_DIR, wsDir, { recursive: true });
      const checkRes = runCmd(extractedDesktop, [
        '--workspace',
        wsDir,
        '--config',
        cfgPath,
        '--check',
      ]);
      assert.equal(
        checkRes.status,
        0,
        `extracted worldtree-desktop --check failed:\n${checkRes.stdout}\n${checkRes.stderr}`
      );
      assert.ok(checkRes.stdout.includes('节点无重叠: 是'), checkRes.stdout);
      assert.ok(checkRes.stdout.includes('闭环数量: 0'), checkRes.stdout);
      assert.ok(checkRes.stdout.includes(`工作区: ${wsDir}`), checkRes.stdout);

      fs.writeFileSync(cfgPath, JSON.stringify({ workspaceDir: wsDir }), 'utf8');
      const cfgCheckRes = runCmd(extractedDesktop, ['--config', cfgPath, '--check']);
      assert.equal(cfgCheckRes.status, 0);
      assert.ok(cfgCheckRes.stdout.includes(`工作区: ${wsDir}`), cfgCheckRes.stdout);
    });
  });

  test('T3-19 (F16 + F13): src-tauri Android config, capabilities, docs, and release-builds.yml align', () => {
    const tauriConf = JSON.parse(readRepoFile('src-tauri/tauri.conf.json'));
    const capabilities = JSON.parse(readRepoFile('src-tauri/capabilities/default.json'));
    const srcTauriCargo = readRepoFile('src-tauri/Cargo.toml');
    const androidDoc = readRepoFile('docs/ANDROID_BUILD.md');
    const releaseYml = loadYaml('.github/workflows/release-builds.yml');

    assert.equal(tauriConf.identifier, 'org.worldtree.knowledgemap');
    assert.equal(tauriConf.build.frontendDist, '../dist');
    assert.ok(tauriConf.bundle.android.minSdkVersion >= 24);
    assert.ok(androidDoc.includes(tauriConf.identifier));
    assert.ok(androidDoc.includes(`minSdkVersion\`: \`${tauriConf.bundle.android.minSdkVersion}\``));

    assert.ok(capabilities.permissions.includes('fs:allow-appdata-write-recursive'));
    assert.ok(capabilities.permissions.includes('fs:allow-document-write-recursive'));
    assert.match(srcTauriCargo, /worldtree-core\s*=\s*\{\s*path\s*=\s*"\.\.\/crates\/worldtree-core"\s*\}/);

    const androidJob = releaseYml.jobs['build-android'];
    const androidSteps = androidJob.steps || [];
    const androidText = androidSteps.map((s) => s.run || '').join('\n');
    const rustSetupStep = androidSteps.find((s) =>
      String(s.uses || '').startsWith('dtolnay/rust-toolchain')
    );
    assert.ok(rustSetupStep, 'Missing dtolnay/rust-toolchain step in build-android');

    for (const target of [
      'aarch64-linux-android',
      'armv7-linux-androideabi',
      'x86_64-linux-android',
    ]) {
      assert.ok(String(rustSetupStep.with?.targets || '').includes(target));
      assert.ok(androidDoc.includes(target));
    }

    assert.ok(androidText.includes('cargo tauri android init --ci'));
    assert.ok(
      androidText.includes(
        'cargo tauri android build --apk --target aarch64 --target armv7 --target x86_64 --ci'
      )
    );

    const checkRes = runCmd('cargo', [
      'check',
      '--manifest-path',
      'src-tauri/Cargo.toml',
      '--offline',
    ]);
    assert.equal(checkRes.status, 0, `src-tauri cargo check failed: ${checkRes.stderr}`);
  });

  test('T3-20 (F17 + F4 + F8): corpus-ci.yml produces accurate PR report metrics on clean vs cyclic corpora', async () => {
    await withTempDir((tmpDir) => {
      const cleanCorpus = path.join(tmpDir, 'clean_corpus');
      const cleanOut = path.join(tmpDir, 'clean_out');
      stageCorpusWithFixture(null, cleanCorpus);
      const cleanRes = runCorpusCiCommands(cleanCorpus, cleanOut);
      const cleanMd = formatCorpusCiPrReport(cleanRes);

      assert.equal(cleanRes.validateExit, 0);
      assert.ok(cleanMd.includes('<!-- worldtree-corpus-ci-report -->'));
      assert.ok(cleanMd.includes('PASS ✅'), cleanMd);
      assert.ok(cleanMd.includes('| Detected Cycles | 0 |'), cleanMd);
      assert.ok(cleanMd.includes(`| Exportable Samples | ${cleanRes.stats.mergedSamples}`), cleanMd);
      assert.ok(!cleanMd.includes('Detected Dependency Cycles'));

      const cyclicCorpus = path.join(tmpDir, 'cyclic_corpus');
      const cyclicOut = path.join(tmpDir, 'cyclic_out');
      stageCorpusWithFixture('cycle_abc', cyclicCorpus);
      const cyclicRes = runCorpusCiCommands(cyclicCorpus, cyclicOut);
      const cyclicMd = formatCorpusCiPrReport(cyclicRes);

      assert.equal(cyclicRes.validateExit, 1);
      assert.ok(cyclicMd.includes('<!-- worldtree-corpus-ci-report -->'));
      assert.ok(cyclicMd.includes('FAIL ❌'), cyclicMd);
      assert.ok(cyclicMd.includes('### Detected Dependency Cycles'), cyclicMd);
      assert.ok(cyclicMd.includes('概念甲 → 概念乙 → 概念丙 → 概念甲'), cyclicMd);
      assert.ok(cyclicMd.includes('### Blocking Validation Errors'), cyclicMd);
      assert.ok(cyclicMd.includes('[CIRCULAR_DEPENDENCY]'), cyclicMd);
    });
  });
});
