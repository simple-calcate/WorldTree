import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import {
  REPO_ROOT,
  SEED_CORPUS_DIR,
  assertExecutable,
  formatCorpusCiPrReport,
  getReleaseCliBin,
  getReleaseDesktopBin,
  listDirsRecursive,
  loadYaml,
  readRepoFile,
  runCmd,
  runCorpusCiCommands,
  stageCorpusWithFixture,
  validateJsonlMessagesFile,
  validateXmlWellFormed,
  withTempDir,
} from './packaging_helpers.mjs';

describe('Tier 4 — Packaging & CI End-to-End Scenarios (S8)', { concurrency: 1 }, () => {
  test('T4-S8 (S8): Linux release build, packaging (.deb + AppDir), Windows/Android validation, and CI gate', async () => {
    // 1. Build release worldtree-cli and worldtree-desktop and verify ldd
    const buildRes = runCmd('cargo', [
      'build',
      '--release',
      '--offline',
      '-p',
      'worldtree-desktop',
      '-p',
      'worldtree-cli',
    ]);
    assert.equal(buildRes.status, 0, `Release build failed: ${buildRes.stderr}`);

    const cliBin = getReleaseCliBin();
    const desktopBin = getReleaseDesktopBin();
    assertExecutable(cliBin);
    assertExecutable(desktopBin);

    for (const bin of [cliBin, desktopBin]) {
      const lddRes = runCmd('ldd', [bin]);
      assert.equal(lddRes.status, 0, `ldd failed on ${bin}: ${lddRes.stderr}`);
      assert.ok(!lddRes.stdout.includes('not found'), `Unresolved libs in ${bin}:\n${lddRes.stdout}`);
    }

    await withTempDir((tmpDir) => {
      // 2. Stage .deb and WorldTree.AppDir into isolated temp directories
      const debOut = path.join(tmpDir, 'deb_out');
      const appOut = path.join(tmpDir, 'app_out');
      const extractDir = path.join(tmpDir, 'deb_extract');
      const wsDir = path.join(tmpDir, 'ws');
      const cfgPath = path.join(tmpDir, 'cfg.json');
      const exportOut = path.join(tmpDir, 'export_out');

      assert.equal(runCmd('bash', ['packaging/linux/build-deb.sh', '--out-dir', debOut]).status, 0);
      assert.equal(runCmd('bash', ['packaging/linux/build-appimage.sh', '--out-dir', appOut]).status, 0);

      const debPath = path.join(debOut, 'worldtree-desktop_0.1.0_amd64.deb');
      assert.ok(fs.existsSync(debPath), 'Missing staged .deb');
      fs.mkdirSync(extractDir, { recursive: true });
      assert.equal(runCmd('ar', ['x', debPath], { cwd: extractDir }).status, 0);
      const dataTarList = runCmd('tar', ['-tzf', path.join(extractDir, 'data.tar.gz')]);
      assert.equal(dataTarList.status, 0);
      assert.ok(dataTarList.stdout.includes('./usr/bin/worldtree-desktop'));
      assert.ok(dataTarList.stdout.includes('./usr/bin/worldtree-cli'));

      const appDir = path.join(appOut, 'WorldTree.AppDir');
      const appRun = path.join(appDir, 'AppRun');
      assertExecutable(appRun);
      for (const dir of listDirsRecursive(appDir)) {
        assert.equal(fs.statSync(dir).mode & 0o777, 0o755, `Non-0755 dir: ${dir}`);
      }

      // 3. Execute staged AppRun --cli validate/export and staged worldtree-desktop --check
      fs.cpSync(SEED_CORPUS_DIR, wsDir, { recursive: true });
      assert.equal(runCmd(appRun, ['--cli', 'validate', '--root', wsDir]).status, 0);
      assert.equal(runCmd(appRun, ['--cli', 'export', '--root', wsDir, '--out', exportOut]).status, 0);
      validateJsonlMessagesFile(path.join(exportOut, 'concepts_qa.jsonl'), 1);
      validateJsonlMessagesFile(path.join(exportOut, 'recursive_dialogues.jsonl'), 1);
      validateJsonlMessagesFile(path.join(exportOut, 'logic_reasoning.jsonl'), 1);
      validateJsonlMessagesFile(path.join(exportOut, 'dataset_merged.jsonl'), 28);

      const deskCheck = runCmd(path.join(appDir, 'usr/bin/worldtree-desktop'), [
        '--workspace',
        wsDir,
        '--config',
        cfgPath,
        '--check',
      ]);
      assert.equal(deskCheck.status, 0, `desktop --check failed: ${deskCheck.stderr}`);
      assert.ok(deskCheck.stdout.includes('节点无重叠: 是'));
      assert.ok(deskCheck.stdout.includes('闭环数量: 0'));

      // 4. Validate Windows and Android configs & src-tauri isolation
      const wxs = readRepoFile('packaging/windows/worldtree.wxs');
      const ps1 = readRepoFile('packaging/windows/package-zip.ps1');
      validateXmlWellFormed(wxs);
      assert.ok(wxs.includes('worldtree-desktop.exe') && ps1.includes('worldtree-cli.exe'));

      const tauriConf = JSON.parse(readRepoFile('src-tauri/tauri.conf.json'));
      const androidDoc = readRepoFile('docs/ANDROID_BUILD.md');
      assert.equal(tauriConf.identifier, 'org.worldtree.knowledgemap');
      assert.ok(androidDoc.includes('cargo tauri android build --apk --target aarch64 --target armv7 --target x86_64 --ci'));

      const tauriCheck = runCmd('cargo', [
        'check',
        '--manifest-path',
        'src-tauri/Cargo.toml',
        '--offline',
      ]);
      assert.equal(tauriCheck.status, 0, `src-tauri cargo check failed: ${tauriCheck.stderr}`);
      const gpuiTree = runCmd('cargo', [
        'tree',
        '--manifest-path',
        'src-tauri/Cargo.toml',
        '--offline',
        '-i',
        'gpui-pre',
      ]);
      assert.ok(gpuiTree.status !== 0 || gpuiTree.stdout.trim() === '');

      // 5. Execute corpus-ci.yml pipeline on clean PR corpus (PASS) and cyclic PR corpus (FAIL)
      const ciYaml = loadYaml('.github/workflows/corpus-ci.yml');
      const releaseYaml = loadYaml('.github/workflows/release-builds.yml');
      assert.ok(ciYaml.jobs?.['validate-corpus']);
      assert.ok(releaseYaml.jobs?.release);

      const cleanCiOut = path.join(tmpDir, 'ci_clean');
      const cleanRes = runCorpusCiCommands(wsDir, cleanCiOut, cliBin);
      assert.equal(cleanRes.validateExit, 0);
      assert.equal(cleanRes.report.ok, true);
      const cleanReportMd = formatCorpusCiPrReport(cleanRes);
      assert.ok(cleanReportMd.includes('PASS ✅'));

      const cyclicWs = path.join(tmpDir, 'ws_cyclic');
      const cyclicCiOut = path.join(tmpDir, 'ci_cyclic');
      stageCorpusWithFixture('cycle_abc', cyclicWs);
      const cyclicRes = runCorpusCiCommands(cyclicWs, cyclicCiOut, cliBin);
      assert.equal(cyclicRes.validateExit, 1);
      assert.equal(cyclicRes.report.ok, false);
      const cyclicReportMd = formatCorpusCiPrReport(cyclicRes);
      assert.ok(cyclicReportMd.includes('FAIL ❌'));
      assert.ok(cyclicReportMd.includes('概念甲 → 概念乙 → 概念丙 → 概念甲'));
    });
  });
});
