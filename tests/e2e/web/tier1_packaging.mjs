import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';
import {
  REPO_ROOT,
  assertExecutable,
  findRustupBinary,
  getReleaseCliBin,
  getReleaseDesktopBin,
  listFilesRecursive,
  loadYaml,
  readRepoFile,
  runCmd,
  runCorpusCiCommands,
  validateJsonlMessagesFile,
  validateXmlWellFormed,
  withTempDir,
} from './packaging_helpers.mjs';

describe('Tier 1 — Packaging & CI Happy Path (F15–F17)', { concurrency: 1 }, () => {
  test('T1-F15-01: release build succeeds for worldtree-desktop and worldtree-cli', () => {
    const res = runCmd('cargo', [
      'build',
      '--release',
      '--offline',
      '-p',
      'worldtree-desktop',
      '-p',
      'worldtree-cli',
    ]);
    assert.equal(
      res.status,
      0,
      `cargo build --release failed:\nstdout:\n${res.stdout}\nstderr:\n${res.stderr}`
    );

    const desktopBin = getReleaseDesktopBin();
    const cliBin = getReleaseCliBin();
    assertExecutable(desktopBin);
    assertExecutable(cliBin);

    assert.ok(fs.statSync(desktopBin).size > 1_000_000, 'worldtree-desktop binary unexpectedly small');
    assert.ok(fs.statSync(cliBin).size > 100_000, 'worldtree-cli binary unexpectedly small');
  });

  test('T1-F15-02: ldd confirms all shared libraries resolve on Linux', () => {
    for (const binPath of [getReleaseDesktopBin(), getReleaseCliBin()]) {
      const res = runCmd('ldd', [binPath]);
      assert.equal(res.status, 0, `ldd failed for ${binPath}: ${res.stderr}`);
      assert.ok(
        !res.stdout.includes('not found'),
        `Unresolved shared libraries in ${binPath}:\n${res.stdout}`
      );
      assert.ok(res.stdout.includes('libc.so.6'), `Expected libc.so.6 in ldd output for ${binPath}`);
    }

    const desktopLdd = runCmd('ldd', [getReleaseDesktopBin()]);
    assert.ok(
      desktopLdd.stdout.includes('libxcb') && desktopLdd.stdout.includes('libxkbcommon'),
      `Expected X11/xkbcommon linkage in worldtree-desktop:\n${desktopLdd.stdout}`
    );
  });

  test('T1-F15-03: Linux .deb packaging stages valid archive and metadata', async () => {
    await withTempDir((tmpDir) => {
      const debRes = runCmd('bash', ['packaging/linux/build-deb.sh', '--out-dir', tmpDir]);
      assert.equal(
        debRes.status,
        0,
        `build-deb.sh failed:\nstdout:\n${debRes.stdout}\nstderr:\n${debRes.stderr}`
      );

      const debPath = path.join(tmpDir, 'worldtree-desktop_0.1.0_amd64.deb');
      assert.ok(fs.existsSync(debPath), `Missing .deb output at ${debPath}`);
      assert.ok(fs.statSync(debPath).size > 100_000, '.deb file size unexpectedly small');

      const arList = runCmd('ar', ['-t', debPath]);
      assert.equal(arList.status, 0, `ar -t failed: ${arList.stderr}`);
      const members = arList.stdout.trim().split('\n').map((s) => s.trim());
      assert.deepEqual(members, ['debian-binary', 'control.tar.gz', 'data.tar.gz']);

      const extractDir = path.join(tmpDir, 'extract');
      fs.mkdirSync(extractDir, { recursive: true });
      const arExtract = runCmd('ar', ['x', debPath], { cwd: extractDir });
      assert.equal(arExtract.status, 0, `ar x failed: ${arExtract.stderr}`);

      const ctrlRes = runCmd('tar', ['-xzOf', path.join(extractDir, 'control.tar.gz'), './control']);
      assert.equal(ctrlRes.status, 0, `Failed to read ./control from control.tar.gz: ${ctrlRes.stderr}`);
      assert.match(ctrlRes.stdout, /^Package:\s*worldtree-desktop$/m);
      assert.match(ctrlRes.stdout, /^Version:\s*0\.1\.0$/m);
      assert.match(ctrlRes.stdout, /^Architecture:\s*amd64$/m);
      const sizeMatch = ctrlRes.stdout.match(/^Installed-Size:\s*(\d+)$/m);
      assert.ok(sizeMatch && Number(sizeMatch[1]) > 0, `Expected Installed-Size > 0 in:\n${ctrlRes.stdout}`);

      const dataListRes = runCmd('tar', ['-tzf', path.join(extractDir, 'data.tar.gz')]);
      assert.equal(dataListRes.status, 0, `Failed to list data.tar.gz: ${dataListRes.stderr}`);
      const entries = new Set(dataListRes.stdout.trim().split('\n').map((s) => s.trim()));

      for (const requiredEntry of [
        './usr/bin/worldtree-desktop',
        './usr/bin/worldtree-cli',
        './usr/share/applications/org.worldtree.knowledgemap.desktop',
        './usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png',
        './usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png',
        './usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png',
        './usr/share/doc/worldtree-desktop/copyright',
      ]) {
        assert.ok(entries.has(requiredEntry), `Missing .deb data entry: ${requiredEntry}`);
      }

      const seedFiles = listFilesRecursive(path.join(REPO_ROOT, 'seed-corpus'));
      assert.equal(seedFiles.length, 11, 'Expected 11 seed-corpus files');
      for (const rel of seedFiles) {
        const expectedEntry = `./usr/share/worldtree/seed-corpus/${rel}`;
        assert.ok(entries.has(expectedEntry), `Missing seed-corpus entry in .deb: ${expectedEntry}`);
      }
    });
  });

  test('T1-F15-04: Linux AppDir/AppImage staging and AppRun are valid', async () => {
    await withTempDir((tmpDir) => {
      const appRes = runCmd('bash', ['packaging/linux/build-appimage.sh', '--out-dir', tmpDir]);
      assert.equal(
        appRes.status,
        0,
        `build-appimage.sh failed:\nstdout:\n${appRes.stdout}\nstderr:\n${appRes.stderr}`
      );

      const appDir = path.join(tmpDir, 'WorldTree.AppDir');
      const appRun = path.join(appDir, 'AppRun');
      assertExecutable(appRun);
      const appRunSrc = fs.readFileSync(appRun, 'utf8');
      assert.ok(!appRunSrc.includes('GDK_BACKEND=x11'), 'AppRun must not force GDK_BACKEND=x11');

      const desktopPath = path.join(appDir, 'org.worldtree.knowledgemap.desktop');
      const validateDesktop = runCmd('desktop-file-validate', [desktopPath]);
      assert.equal(
        validateDesktop.status,
        0,
        `desktop-file-validate failed:\n${validateDesktop.stdout}\n${validateDesktop.stderr}`
      );

      for (const rel of [
        '.DirIcon',
        'worldtree-desktop.png',
        'usr/bin/worldtree-desktop',
        'usr/bin/worldtree-cli',
        'usr/share/applications/org.worldtree.knowledgemap.desktop',
        'usr/share/icons/hicolor/256x256/apps/worldtree-desktop.png',
        'usr/share/icons/hicolor/128x128/apps/worldtree-desktop.png',
        'usr/share/icons/hicolor/32x32/apps/worldtree-desktop.png',
        'usr/share/worldtree/seed-corpus/concepts/knowledge.md',
        'usr/share/worldtree/seed-corpus/logic/logic_causal_control_variable.md',
      ]) {
        assert.ok(fs.existsSync(path.join(appDir, rel)), `Missing AppDir asset: ${rel}`);
      }

      const appImageFile = path.join(tmpDir, 'worldtree-desktop-0.1.0-x86_64.AppImage');
      const appDirArchive = path.join(tmpDir, 'worldtree-desktop-0.1.0-x86_64-appdir.tar.gz');
      assert.ok(
        fs.existsSync(appImageFile) || fs.existsSync(appDirArchive),
        'Expected either .AppImage or -appdir.tar.gz output'
      );

      const cliViaAppRun = runCmd(appRun, ['--cli', 'stats', '--root', REPO_ROOT, '--json']);
      assert.equal(cliViaAppRun.status, 0, `AppRun --cli stats failed: ${cliViaAppRun.stderr}`);
      const stats = JSON.parse(cliViaAppRun.stdout);
      assert.ok(stats.totalConcepts >= 8);
      assert.ok(stats.mergedSamples >= 28);
    });
  });

  test('T1-F15-05: release worldtree-cli validates and exports seed-corpus', async () => {
    await withTempDir((tmpDir) => {
      const cliBin = getReleaseCliBin();
      const valRes = runCmd(cliBin, ['validate', '--root', REPO_ROOT]);
      assert.equal(valRes.status, 0, `validate failed:\n${valRes.stderr}`);

      const statsRes = runCmd(cliBin, ['stats', '--root', REPO_ROOT, '--json']);
      assert.equal(statsRes.status, 0, `stats failed:\n${statsRes.stderr}`);
      const stats = JSON.parse(statsRes.stdout);
      assert.ok(stats.maxDepth >= 3, `Expected maxDepth >= 3, got ${stats.maxDepth}`);
      assert.equal(stats.redLinkCount, 3);
      assert.ok(stats.mergedSamples >= 28);
      assert.equal(stats.totalConcepts, 8);
      assert.equal(stats.totalLogicCards, 3);

      const exportOut = path.join(tmpDir, 'export');
      const expRes = runCmd(cliBin, ['export', '--root', REPO_ROOT, '--out', exportOut]);
      assert.equal(expRes.status, 0, `export failed:\n${expRes.stderr}`);

      const qaCount = validateJsonlMessagesFile(path.join(exportOut, 'concepts_qa.jsonl'), 1);
      const dlgCount = validateJsonlMessagesFile(path.join(exportOut, 'recursive_dialogues.jsonl'), 1);
      const logicCount = validateJsonlMessagesFile(path.join(exportOut, 'logic_reasoning.jsonl'), 1);
      const mergedCount = validateJsonlMessagesFile(path.join(exportOut, 'dataset_merged.jsonl'), 28);

      const exportStats = JSON.parse(fs.readFileSync(path.join(exportOut, 'export_stats.json'), 'utf8'));
      assert.equal(exportStats.qaSamples, qaCount);
      assert.equal(exportStats.dialogueSamples, dlgCount);
      assert.equal(exportStats.logicSamples, logicCount);
      assert.equal(exportStats.mergedSamples, mergedCount);
    });
  });

  test('T1-F16-01: Windows packaging configs reference valid targets and assets', () => {
    const ps1 = readRepoFile('packaging/windows/package-zip.ps1');
    const wxs = readRepoFile('packaging/windows/worldtree.wxs');

    for (const expected of [
      'worldtree-desktop.exe',
      'worldtree-cli.exe',
      'src-tauri\\icons\\icon.ico',
      'seed-corpus',
      'Compress-Archive',
    ]) {
      assert.ok(ps1.includes(expected), `package-zip.ps1 missing reference: ${expected}`);
    }

    assert.ok(wxs.trimStart().startsWith('<?xml'), 'worldtree.wxs missing XML declaration');
    assert.ok(wxs.includes('xmlns="http://wixtoolset.org/schemas/v4/wxs"'), 'worldtree.wxs must use WiX v4 schema');
    validateXmlWellFormed(wxs);

    for (const expected of [
      '$(var.BinDir)\\worldtree-desktop.exe',
      '$(var.BinDir)\\worldtree-cli.exe',
      '$(var.RepoRoot)\\src-tauri\\icons\\icon.ico',
      'WorldTreeStartMenuShortcut',
      'SeedCorpusComponents',
    ]) {
      assert.ok(wxs.includes(expected), `worldtree.wxs missing reference: ${expected}`);
    }

    assert.ok(fs.existsSync(path.join(REPO_ROOT, 'src-tauri/icons/icon.ico')), 'Missing src-tauri/icons/icon.ico');

    const wxsSeedMatches = [...wxs.matchAll(/\$\(var\.RepoRoot\)\\(seed-corpus\\[^"<\s]+)/g)].map((m) => m[1]);
    assert.equal(wxsSeedMatches.length, 11, `Expected 11 seed-corpus files in worldtree.wxs, got ${wxsSeedMatches.length}`);
    for (const winRel of wxsSeedMatches) {
      const posixRel = winRel.replace(/\\/g, '/');
      assert.ok(fs.existsSync(path.join(REPO_ROOT, posixRel)), `WXS references missing file: ${posixRel}`);
    }
  });

  test('T1-F16-02: src-tauri/tauri.conf.json has valid bundle and Android config', () => {
    const tauriConf = JSON.parse(readRepoFile('src-tauri/tauri.conf.json'));
    const capabilities = JSON.parse(readRepoFile('src-tauri/capabilities/default.json'));

    assert.equal(tauriConf.productName, 'WorldTree');
    assert.equal(tauriConf.version, '0.1.0');
    assert.equal(tauriConf.identifier, 'org.worldtree.knowledgemap');
    assert.equal(tauriConf.build.beforeBuildCommand, 'npm run build');
    assert.equal(tauriConf.build.frontendDist, '../dist');
    assert.equal(tauriConf.bundle.active, true);
    assert.ok(tauriConf.bundle.android.minSdkVersion >= 24);
    assert.ok(Array.isArray(tauriConf.bundle.icon) && tauriConf.bundle.icon.length >= 4);

    for (const iconRel of tauriConf.bundle.icon) {
      const fullIconPath = path.join(REPO_ROOT, 'src-tauri', iconRel);
      assert.ok(fs.existsSync(fullIconPath), `Missing Tauri bundle icon: ${fullIconPath}`);
    }

    for (const perm of [
      'core:default',
      'fs:default',
      'fs:allow-appdata-read-recursive',
      'fs:allow-appdata-write-recursive',
      'fs:allow-document-read-recursive',
      'fs:allow-document-write-recursive',
    ]) {
      assert.ok(
        capabilities.permissions.includes(perm),
        `capabilities/default.json missing permission: ${perm}`
      );
    }
  });

  test('T1-F16-03: docs/ANDROID_BUILD.md and docs/PACKAGING.md document full build steps', () => {
    const androidDoc = readRepoFile('docs/ANDROID_BUILD.md');
    const packagingDoc = readRepoFile('docs/PACKAGING.md');

    for (const term of [
      'cargo tauri android init --ci',
      'JDK 17',
      'JAVA_HOME',
      'ANDROID_HOME',
      'NDK_HOME',
      'cargo tauri android build --apk',
      '--target aarch64 --target armv7 --target x86_64 --ci',
      'keystore.properties',
    ]) {
      assert.ok(androidDoc.includes(term), `ANDROID_BUILD.md missing required section/term: ${term}`);
    }

    for (const term of [
      'build-deb.sh',
      'build-appimage.sh',
      'package-zip.ps1',
      'worldtree.wxs',
      'ANDROID_BUILD.md',
      'corpus-ci.yml',
      'release-builds.yml',
    ]) {
      assert.ok(packagingDoc.includes(term), `PACKAGING.md missing required section/term: ${term}`);
    }
  });

  test('T1-F16-04: Android Rust targets align across docs, CI, and src-tauri', () => {
    const srcTauriCargo = readRepoFile('src-tauri/Cargo.toml');
    const androidDoc = readRepoFile('docs/ANDROID_BUILD.md');
    const releaseYmlRaw = readRepoFile('.github/workflows/release-builds.yml');

    assert.match(srcTauriCargo, /crate-type\s*=\s*\[\s*"staticlib"\s*,\s*"cdylib"\s*,\s*"rlib"\s*\]/);
    assert.match(srcTauriCargo, /edition\s*=\s*"2024"/);
    assert.match(srcTauriCargo, /rust-version\s*=\s*"1\.100"/);

    const requiredTargets = [
      'aarch64-linux-android',
      'armv7-linux-androideabi',
      'x86_64-linux-android',
    ];
    for (const target of requiredTargets) {
      assert.ok(androidDoc.includes(target), `ANDROID_BUILD.md missing target: ${target}`);
      assert.ok(releaseYmlRaw.includes(target), `release-builds.yml missing target: ${target}`);
    }

    const rustupBin = findRustupBinary();
    if (rustupBin) {
      const targetRes = runCmd(rustupBin, ['target', 'list', '--installed']);
      assert.equal(targetRes.status, 0, `rustup target list failed: ${targetRes.stderr}`);
      const installed = new Set(targetRes.stdout.trim().split('\n').map((s) => s.trim()));
      for (const target of requiredTargets) {
        assert.ok(installed.has(target), `Host rustup missing installed target: ${target}`);
      }
    } else {
      assert.ok(androidDoc.includes('rustup target add'), 'ANDROID_BUILD.md must document rustup target add');
    }
  });

  test('T1-F16-05: src-tauri checks cleanly offline without desktop-only libs', () => {
    const checkRes = runCmd('cargo', [
      'check',
      '--manifest-path',
      'src-tauri/Cargo.toml',
      '--offline',
    ]);
    assert.equal(
      checkRes.status,
      0,
      `cargo check src-tauri failed:\nstdout:\n${checkRes.stdout}\nstderr:\n${checkRes.stderr}`
    );

    for (const forbiddenCrate of ['gpui-pre', 'ely-gpui-component', 'libgit2-sys', 'git2', 'openssl-sys']) {
      const treeRes = runCmd('cargo', [
        'tree',
        '--manifest-path',
        'src-tauri/Cargo.toml',
        '--offline',
        '-i',
        forbiddenCrate,
      ]);
      const combined = `${treeRes.stdout}\n${treeRes.stderr}`;
      assert.ok(
        treeRes.status !== 0 || treeRes.stdout.trim() === '',
        `src-tauri must not depend on ${forbiddenCrate}, got:\n${combined}`
      );
    }
  });

  test('T1-F17-01: corpus-ci.yml is valid YAML triggered on corpus PRs', () => {
    const ci = loadYaml('.github/workflows/corpus-ci.yml');
    assert.ok(ci && typeof ci === 'object');
    assert.ok(ci.on && ci.on.pull_request && Array.isArray(ci.on.pull_request.paths));

    const paths = ci.on.pull_request.paths;
    for (const expectedPath of [
      'concepts/**',
      'logic/**',
      'seed-corpus/**',
      'crates/worldtree-core/**',
      'crates/worldtree-cli/**',
    ]) {
      assert.ok(paths.includes(expectedPath), `corpus-ci.yml pull_request.paths missing: ${expectedPath}`);
    }
    assert.ok('workflow_dispatch' in ci.on, 'corpus-ci.yml should allow workflow_dispatch');
  });

  test('T1-F17-02: corpus-ci.yml builds/runs worldtree-cli without npm ci mismatch', () => {
    const ci = loadYaml('.github/workflows/corpus-ci.yml');
    const steps = ci.jobs?.['validate-corpus']?.steps || [];
    assert.ok(steps.length >= 5, 'Expected validate-corpus steps');

    const allRuns = steps.map((s) => s.run || '').join('\n');
    assert.ok(allRuns.includes('cargo build --release --locked -p worldtree-cli'));
    assert.ok(allRuns.includes('./target/release/worldtree-cli validate --root .'));
    assert.ok(allRuns.includes('./target/release/worldtree-cli validate --root . --json'));
    assert.ok(allRuns.includes('./target/release/worldtree-cli stats --root . --json'));
    assert.ok(!allRuns.includes('npm ci'), 'corpus-ci.yml must not invoke npm ci');
  });

  test('T1-F17-03: corpus-ci.yml includes PR validation report comment step', () => {
    const ci = loadYaml('.github/workflows/corpus-ci.yml');
    const steps = ci.jobs?.['validate-corpus']?.steps || [];

    const commentStep = steps.find(
      (s) => typeof s.uses === 'string' && s.uses.startsWith('actions/github-script@')
    );
    assert.ok(commentStep, 'Missing actions/github-script step in corpus-ci.yml');
    assert.ok(
      String(commentStep.if || '').includes("github.event_name == 'pull_request'") &&
        String(commentStep.if || '').includes('always()'),
      `Comment step condition unexpected: ${commentStep.if}`
    );

    const script = commentStep.with?.script || '';
    for (const token of [
      '<!-- worldtree-corpus-ci-report -->',
      'listComments',
      'createComment',
      'updateComment',
      'Detected Dependency Cycles',
      'Blocking Validation Errors',
    ]) {
      assert.ok(script.includes(token), `github-script missing expected logic: ${token}`);
    }

    const gateStep = steps.find((s) => s.name === 'Enforce Validation Gate');
    assert.ok(gateStep, 'Missing Enforce Validation Gate step');
    assert.ok(String(gateStep.if || '').includes("steps.validate.outputs.validate_exit != '0'"));
    assert.ok(String(gateStep.run || '').includes('exit 1'));
  });

  test('T1-F17-04: release-builds.yml is valid YAML covering Linux, Windows, and Android', () => {
    const rel = loadYaml('.github/workflows/release-builds.yml');
    assert.ok(rel && typeof rel === 'object');
    assert.ok(rel.on?.push?.tags?.includes('v*'), 'release-builds.yml must trigger on v* tags');

    const jobs = rel.jobs || {};
    for (const jobName of ['build-linux', 'build-windows', 'build-android', 'release']) {
      assert.ok(jobs[jobName], `Missing release job: ${jobName}`);
    }
    assert.deepEqual(jobs.release.needs, ['build-linux', 'build-windows', 'build-android']);

    const linuxSteps = jobs['build-linux'].steps || [];
    const linuxAppImageStep = linuxSteps.find((s) =>
      String(s.run || '').includes('build-appimage.sh')
    );
    assert.ok(linuxAppImageStep, 'build-linux missing build-appimage.sh step');
    assert.equal(linuxAppImageStep.env?.APPIMAGE_EXTRACT_AND_RUN, '1');
    const linuxText = linuxSteps.map((s) => s.run || '').join('\n');
    assert.ok(linuxText.includes('build-deb.sh'));

    const windowsText = (jobs['build-windows'].steps || []).map((s) => s.run || '').join('\n');
    assert.ok(windowsText.includes('package-zip.ps1'));
    assert.ok(windowsText.includes('wix --version 4.*'));
    assert.ok(windowsText.includes('packaging/windows/worldtree.wxs'));

    const androidText = (jobs['build-android'].steps || []).map((s) => s.run || '').join('\n');
    assert.ok(
      androidText.includes(
        'cargo tauri android build --apk --target aarch64 --target armv7 --target x86_64 --ci'
      )
    );
  });

  test('T1-F17-05: corpus-ci.yml validation commands pass on clean seed-corpus', async () => {
    await withTempDir((tmpDir) => {
      const res = runCorpusCiCommands(REPO_ROOT, tmpDir);
      assert.equal(res.validateCliStatus, 0);
      assert.equal(res.jsonCliStatus, 0);
      assert.equal(res.statsCliStatus, 0);
      assert.equal(res.validateExit, 0);
      assert.equal(res.report.ok, true);
      assert.equal(res.report.validation.errorCount, 0);
      assert.equal(res.report.dag.cycles.length, 0);
      assert.ok(res.stats.mergedSamples >= 28);
    });
  });
});
