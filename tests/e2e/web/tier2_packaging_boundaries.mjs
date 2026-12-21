import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import {
  REPO_ROOT,
  SEED_CORPUS_DIR,
  getReleaseDesktopBin,
  listDirsRecursive,
  listFilesRecursive,
  loadYaml,
  readRepoFile,
  runCmd,
  runCorpusCiCommands,
  stageCorpusWithFixture,
  withTempDir,
} from './packaging_helpers.mjs';

describe('Tier 2 — Packaging & CI Boundaries & Errors (F15–F17)', { concurrency: 1 }, () => {
  test('T2-F15-01: packaging scripts fail cleanly when target binaries are missing', async () => {
    await withTempDir((tmpDir) => {
      const emptyBin = path.join(tmpDir, 'empty_bin');
      const outDir = path.join(tmpDir, 'out');
      fs.mkdirSync(emptyBin, { recursive: true });

      const debRes = runCmd('bash', [
        'packaging/linux/build-deb.sh',
        '--bin-dir',
        emptyBin,
        '--out-dir',
        outDir,
      ]);
      assert.equal(debRes.status, 1, 'Expected build-deb.sh to fail with exit 1 on missing binaries');
      assert.match(debRes.stderr, /missing or non-executable binary/i);

      const appRes = runCmd('bash', [
        'packaging/linux/build-appimage.sh',
        '--bin-dir',
        emptyBin,
        '--out-dir',
        outDir,
      ]);
      assert.equal(appRes.status, 1, 'Expected build-appimage.sh to fail with exit 1 on missing binaries');
      assert.match(appRes.stderr, /missing or non-executable binary/i);
    });
  });

  test('T2-F15-02: .deb DEBIAN/control lists required X11/Wayland/Vulkan/Fontconfig deps', async () => {
    const controlIn = readRepoFile('packaging/linux/DEBIAN/control.in');
    const requiredDeps = [
      'libx11-6',
      'libxcb1',
      'libxkbcommon0',
      'libxkbcommon-x11-0',
      'libwayland-client0',
      'libvulkan1',
      'libfontconfig1',
      'libfreetype6',
    ];
    for (const dep of requiredDeps) {
      assert.ok(controlIn.includes(dep), `DEBIAN/control.in missing dependency: ${dep}`);
    }

    await withTempDir((tmpDir) => {
      const debRes = runCmd('bash', ['packaging/linux/build-deb.sh', '--out-dir', tmpDir]);
      assert.equal(debRes.status, 0, `build-deb.sh failed: ${debRes.stderr}`);

      const extractDir = path.join(tmpDir, 'extract');
      fs.mkdirSync(extractDir, { recursive: true });
      const arExtract = runCmd(
        'ar',
        ['x', path.join(tmpDir, 'worldtree-desktop_0.1.0_amd64.deb')],
        { cwd: extractDir }
      );
      assert.equal(arExtract.status, 0, `ar x failed: ${arExtract.stderr}`);

      const ctrlRes = runCmd('tar', ['-xzOf', path.join(extractDir, 'control.tar.gz'), './control']);
      assert.equal(ctrlRes.status, 0, `tar extract ./control failed: ${ctrlRes.stderr}`);

      const dependsLine = ctrlRes.stdout
        .split('\n')
        .find((line) => line.startsWith('Depends:'));
      assert.ok(dependsLine, 'Generated control file missing Depends: line');
      for (const dep of requiredDeps) {
        assert.ok(dependsLine.includes(dep), `Generated control Depends missing ${dep}: ${dependsLine}`);
      }
    });
  });

  test('T2-F15-03: AppImage AppRun rejects GDK_BACKEND=x11 and handles --cli', async () => {
    const appRunSrc = readRepoFile('packaging/linux/AppRun');
    const buildAppImageSrc = readRepoFile('packaging/linux/build-appimage.sh');

    assert.ok(!appRunSrc.includes('GDK_BACKEND=x11'), 'AppRun must not force GDK_BACKEND=x11');
    assert.ok(
      buildAppImageSrc.includes('grep -q "GDK_BACKEND=x11" "$APPRUN_SRC"'),
      'build-appimage.sh must guard against GDK_BACKEND=x11'
    );

    await withTempDir((tmpDir) => {
      const appRes = runCmd('bash', ['packaging/linux/build-appimage.sh', '--out-dir', tmpDir]);
      assert.equal(appRes.status, 0, `build-appimage.sh failed: ${appRes.stderr}`);

      const appDir = path.join(tmpDir, 'WorldTree.AppDir');
      for (const dirPath of listDirsRecursive(appDir)) {
        const mode = fs.statSync(dirPath).mode & 0o777;
        assert.equal(
          mode,
          0o755,
          `Expected 0755 directory permissions on ${dirPath}, got 0${mode.toString(8)}`
        );
      }

      const cliRes = runCmd(path.join(appDir, 'AppRun'), ['--cli', 'validate', '--root', REPO_ROOT]);
      assert.equal(cliRes.status, 0, `AppRun --cli validate failed: ${cliRes.stderr}`);
    });
  });

  test('T2-F15-04: .desktop entry passes desktop-file-validate and required keys', () => {
    const desktopRel = 'packaging/linux/org.worldtree.knowledgemap.desktop';
    const desktopAbs = path.join(REPO_ROOT, desktopRel);
    const valRes = runCmd('desktop-file-validate', [desktopAbs]);
    assert.equal(
      valRes.status,
      0,
      `desktop-file-validate failed:\n${valRes.stdout}\n${valRes.stderr}`
    );

    const desktopContent = readRepoFile(desktopRel);
    assert.match(desktopContent, /^Name=WorldTree$/m);
    assert.match(desktopContent, /^Exec=worldtree-desktop$/m);
    assert.match(desktopContent, /^Type=Application$/m);
    assert.match(desktopContent, /^Icon=worldtree-desktop$/m);
  });

  test('T2-F15-05: release worldtree-desktop runs --help and --check cleanly', async () => {
    const desktopBin = getReleaseDesktopBin();
    const helpRes = runCmd(desktopBin, ['--help']);
    assert.equal(helpRes.status, 0, `--help failed: ${helpRes.stderr}`);
    assert.ok(helpRes.stdout.includes('--workspace'));
    assert.ok(helpRes.stdout.includes('--config'));
    assert.ok(helpRes.stdout.includes('--check'));

    await withTempDir((tmpDir) => {
      const wsDir = path.join(tmpDir, 'ws');
      const cfgPath = path.join(tmpDir, 'desktop-config.json');
      fs.cpSync(SEED_CORPUS_DIR, wsDir, { recursive: true });

      const checkRes = runCmd(desktopBin, [
        '--check',
        '--workspace',
        wsDir,
        '--config',
        cfgPath,
      ]);
      assert.equal(
        checkRes.status,
        0,
        `worldtree-desktop --check failed:\nstdout:\n${checkRes.stdout}\nstderr:\n${checkRes.stderr}`
      );
      assert.ok(checkRes.stdout.includes('节点无重叠: 是'), checkRes.stdout);
      assert.ok(checkRes.stdout.includes('闭环数量: 0'), checkRes.stdout);
      assert.ok(checkRes.stdout.includes(`工作区: ${wsDir}`), checkRes.stdout);

      fs.writeFileSync(cfgPath, JSON.stringify({ workspaceDir: wsDir }), 'utf8');
      const cfgCheckRes = runCmd(desktopBin, ['--check', '--config', cfgPath]);
      assert.equal(cfgCheckRes.status, 0, `--check --config failed: ${cfgCheckRes.stderr}`);
      assert.ok(cfgCheckRes.stdout.includes(`工作区: ${wsDir}`), cfgCheckRes.stdout);

      const fileNotDir = path.join(tmpDir, 'not_a_dir');
      fs.writeFileSync(fileNotDir, 'not a directory', 'utf8');
      const badRes = runCmd(desktopBin, ['--check', '--workspace', fileNotDir]);
      assert.equal(badRes.status, 1, 'Expected exit 1 when --workspace points to a file');
      assert.ok(badRes.stderr.includes('启动失败'), `Expected Chinese error on stderr, got: ${badRes.stderr}`);
    });
  });

  test('T2-F16-01: Windows packaging configs contain no Linux-only .so references', () => {
    const files = ['packaging/windows/package-zip.ps1', 'packaging/windows/worldtree.wxs'];
    const forbidden = ['.so', 'libwayland', 'libxcb', 'appimagetool', 'dpkg'];
    for (const rel of files) {
      const text = readRepoFile(rel);
      for (const token of forbidden) {
        assert.ok(!text.includes(token), `${rel} must not reference Linux-only token: ${token}`);
      }
    }
  });

  test('T2-F16-02: Android tauri.conf.json has valid reverse-DNS identifier and non-empty bundle', () => {
    const conf = JSON.parse(readRepoFile('src-tauri/tauri.conf.json'));
    assert.match(
      conf.identifier,
      /^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*){2,}$/,
      `Invalid reverse-DNS identifier: ${conf.identifier}`
    );
    assert.ok(Array.isArray(conf.bundle?.icon) && conf.bundle.icon.length >= 3);
    assert.ok(conf.app?.windows?.[0]?.minWidth <= 390, 'minWidth must accommodate 390px mobile');
    assert.ok(conf.bundle?.android?.minSdkVersion >= 24);
  });

  test('T2-F16-03: docs/ANDROID_BUILD.md documents NDK_HOME, JDK 17, and --ci pitfalls', () => {
    const doc = readRepoFile('docs/ANDROID_BUILD.md');
    for (const token of [
      'Missing `NDK_HOME`',
      'ANDROID_HOME',
      'Wrong JDK Version',
      'JDK 17',
      'Omitting `--ci`',
      'Rust Toolchain Below `1.100`',
      'Missing `@tauri-apps/cli`',
    ]) {
      assert.ok(doc.includes(token), `ANDROID_BUILD.md missing pitfall coverage: ${token}`);
    }
  });

  test('T2-F16-04: src-tauri Cargo.toml enforces workspace isolation from GPUI', () => {
    const srcTauriCargo = readRepoFile('src-tauri/Cargo.toml');
    const rootCargo = readRepoFile('Cargo.toml');

    assert.match(srcTauriCargo, /^\[workspace\]$/m, 'src-tauri/Cargo.toml must define [workspace]');
    assert.match(rootCargo, /exclude\s*=\s*\[\s*"src-tauri"\s*\]/, 'root Cargo.toml must exclude src-tauri');

    const treeRes = runCmd('cargo', [
      'tree',
      '--manifest-path',
      'src-tauri/Cargo.toml',
      '--offline',
      '-i',
      'gpui-pre',
    ]);
    assert.ok(
      treeRes.status !== 0 || treeRes.stdout.trim() === '',
      `gpui-pre must not appear in src-tauri dependency graph:\n${treeRes.stdout}`
    );
  });

  test('T2-F16-05: Windows/Android/Linux packaging & CI files contain no /home/ hardcodes', () => {
    const targets = [];
    for (const relDir of ['packaging', 'docs', '.github/workflows']) {
      const absDir = path.join(REPO_ROOT, relDir);
      for (const relFile of listFilesRecursive(absDir)) {
        if (relDir === 'packaging' && (relFile.startsWith('linux/dist/') || relFile.startsWith('linux/stage/'))) {
          continue;
        }
        targets.push(path.join(relDir, relFile));
      }
    }
    targets.push(
      'src-tauri/Cargo.toml',
      'src-tauri/tauri.conf.json',
      'src-tauri/capabilities/default.json'
    );

    for (const rel of targets) {
      const content = readRepoFile(rel);
      assert.ok(!content.includes('/home/'), `${rel} contains hardcoded /home/ path`);
      assert.ok(!content.includes('C:\\Users\\'), `${rel} contains hardcoded C:\\Users\\ path`);
      assert.ok(!content.includes('C:/Users/'), `${rel} contains hardcoded C:/Users/ path`);
    }
  });

  test('T2-F17-01: corpus-ci.yml validation fails (exit != 0) on A->B->C->A cycle', async () => {
    await withTempDir((tmpDir) => {
      const corpusDir = path.join(tmpDir, 'corpus');
      const outDir = path.join(tmpDir, 'out');
      stageCorpusWithFixture('cycle_abc', corpusDir);

      const res = runCorpusCiCommands(corpusDir, outDir);
      assert.equal(res.validateCliStatus, 1);
      assert.equal(res.jsonCliStatus, 1);
      assert.equal(res.validateExit, 1);
      assert.equal(res.report.ok, false);
      assert.ok(res.report.dag.cycles.length >= 1);

      const cycleDisplays = res.report.dag.cycles.map((c) => c.pathDisplay).join('\n');
      assert.ok(
        cycleDisplays.includes('概念甲 → 概念乙 → 概念丙 → 概念甲'),
        `Expected 概念甲 → 概念乙 → 概念丙 → 概念甲 in cycles, got:\n${cycleDisplays}`
      );
    });
  });

  test('T2-F17-02: corpus-ci.yml validation fails on missing anchor observableCriterion', async () => {
    await withTempDir((tmpDir) => {
      const corpusDir = path.join(tmpDir, 'corpus');
      const outDir = path.join(tmpDir, 'out');
      stageCorpusWithFixture('invalid_anchor', corpusDir);

      const res = runCorpusCiCommands(corpusDir, outDir);
      assert.equal(res.validateCliStatus, 1);
      assert.equal(res.validateExit, 1);
      assert.equal(res.report.ok, false);

      const issue = res.report.validation.issues.find(
        (i) => i.code === 'MISSING_ANCHOR_CRITERION' && i.severity === 'error'
      );
      assert.ok(issue, 'Expected blocking MISSING_ANCHOR_CRITERION error');
    });
  });

  test('T2-F17-03: corpus-ci.yml validation detects missing boundary (error) and style redlines (warnings)', async () => {
    await withTempDir((tmpDir) => {
      const boundaryCorpus = path.join(tmpDir, 'boundary_corpus');
      const boundaryOut = path.join(tmpDir, 'boundary_out');
      stageCorpusWithFixture('invalid_boundary', boundaryCorpus);

      const boundaryRes = runCorpusCiCommands(boundaryCorpus, boundaryOut);
      assert.equal(boundaryRes.validateCliStatus, 1);
      assert.equal(boundaryRes.validateExit, 1);
      assert.equal(boundaryRes.report.ok, false);
      assert.ok(
        boundaryRes.report.validation.issues.some(
          (i) => i.code === 'MISSING_BOUNDARY' && i.severity === 'error'
        ),
        'Expected blocking MISSING_BOUNDARY error for invalid_boundary'
      );

      const styleCorpus = path.join(tmpDir, 'style_corpus');
      const styleOut = path.join(tmpDir, 'style_out');
      stageCorpusWithFixture('invalid_style', styleCorpus);

      const styleRes = runCorpusCiCommands(styleCorpus, styleOut);
      assert.equal(styleRes.validateCliStatus, 0);
      assert.equal(styleRes.report.ok, true);
      assert.ok(
        styleRes.report.validation.warningCount >= 10,
        `Expected warningCount >= 10, got ${styleRes.report.validation.warningCount}`
      );
      assert.ok(
        styleRes.report.validation.issues.some(
          (i) => i.code === 'STYLE_METAPHOR' && i.severity === 'warning'
        ),
        'Expected STYLE_METAPHOR warning'
      );
      assert.ok(
        styleRes.report.validation.issues.some(
          (i) => i.code === 'STYLE_BUZZWORD' && i.severity === 'warning'
        ),
        'Expected STYLE_BUZZWORD warning'
      );
    });
  });

  test('T2-F17-04: release-builds.yml has no broken npm ci or fuse/libfuse2 traps', () => {
    const rel = loadYaml('.github/workflows/release-builds.yml');
    const linuxSteps = (rel.jobs['build-linux']?.steps || []).map((s) => s.run || '').join('\n');
    const androidSteps = (rel.jobs['build-android']?.steps || []).map((s) => s.run || '').join('\n');

    assert.ok(!/\bfuse\b/.test(linuxSteps), 'build-linux must not apt-install fuse');
    assert.ok(!/\blibfuse2\b/.test(linuxSteps), 'build-linux must not apt-install libfuse2');

    assert.ok(androidSteps.includes('npm ci'), 'build-android runs npm ci');
    assert.ok(
      fs.existsSync(path.join(REPO_ROOT, 'package-lock.json')),
      'package-lock.json must exist alongside npm ci'
    );
    assert.ok(
      androidSteps.includes('--target aarch64 --target armv7 --target x86_64 --ci'),
      'build-android must pass --target filters and --ci'
    );
  });

  test('T2-F17-05: corpus-ci.yml enforces safe PR permissions without contents: write', () => {
    const ci = loadYaml('.github/workflows/corpus-ci.yml');
    assert.equal(ci.permissions?.contents, 'read');
    assert.equal(ci.permissions?.['pull-requests'], 'write');
    assert.ok(!('pull_request_target' in (ci.on || {})), 'Must not use unsafe pull_request_target');

    const steps = ci.jobs?.['validate-corpus']?.steps || [];
    const commentIdx = steps.findIndex(
      (s) => typeof s.uses === 'string' && s.uses.startsWith('actions/github-script@')
    );
    const gateIdx = steps.findIndex((s) => s.name === 'Enforce Validation Gate');

    assert.ok(commentIdx >= 0, 'Missing comment step');
    assert.ok(gateIdx > commentIdx, 'Enforce Validation Gate must follow comment step');
    assert.equal(steps[commentIdx]['continue-on-error'], true);
    assert.ok(String(steps[gateIdx].run || '').includes('exit 1'));
  });
});
