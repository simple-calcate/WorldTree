import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { load as loadYamlString } from 'js-yaml';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

export const REPO_ROOT = path.resolve(__dirname, '../../..');
export const SEED_CORPUS_DIR = path.join(REPO_ROOT, 'seed-corpus');
export const FIXTURES_DIR = path.join(REPO_ROOT, 'tests/e2e/fixtures');
export const RELEASE_DIR = path.join(REPO_ROOT, 'target/release');

export function getReleaseCliBin() {
  return process.env.WORLDTREE_RELEASE_CLI_BIN || path.join(RELEASE_DIR, 'worldtree-cli');
}

export function getReleaseDesktopBin() {
  return process.env.WORLDTREE_RELEASE_DESKTOP_BIN || path.join(RELEASE_DIR, 'worldtree-desktop');
}

export function buildRustEnv(extra = {}) {
  const basePath = process.env.PATH || '';
  const pathWithUsrBin = basePath.startsWith('/usr/bin:') ? basePath : `/usr/bin:${basePath}`;
  return {
    ...process.env,
    PATH: pathWithUsrBin,
    RUSTC: '/usr/bin/rustc',
    ...extra,
  };
}

export function runCmd(cmd, args = [], opts = {}) {
  const { env, ...rest } = opts;
  const result = spawnSync(cmd, args, {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    maxBuffer: 32 * 1024 * 1024,
    env: buildRustEnv(env),
    ...rest,
  });
  if (result.error) {
    throw result.error;
  }
  return {
    status: result.status,
    stdout: result.stdout || '',
    stderr: result.stderr || '',
  };
}

export async function withTempDir(fn, prefix = 'worldtree_e2e_pkg_') {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  try {
    return await fn(tmpDir);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

export function assertExecutable(filePath) {
  assert.ok(fs.existsSync(filePath), `Expected file to exist: ${filePath}`);
  const st = fs.statSync(filePath);
  assert.ok(st.isFile(), `Expected regular file: ${filePath}`);
  assert.notEqual(st.mode & 0o111, 0, `Expected executable permission on: ${filePath}`);
}

export function loadYaml(relPath) {
  const fullPath = path.join(REPO_ROOT, relPath);
  const raw = fs.readFileSync(fullPath, 'utf8');
  return loadYamlString(raw);
}

export function readRepoFile(relPath) {
  return fs.readFileSync(path.join(REPO_ROOT, relPath), 'utf8');
}

export function listFilesRecursive(dir) {
  const out = [];
  function walk(cur, relBase) {
    for (const entry of fs.readdirSync(cur, { withFileTypes: true })) {
      const rel = relBase ? `${relBase}/${entry.name}` : entry.name;
      const full = path.join(cur, entry.name);
      if (entry.isDirectory()) {
        walk(full, rel);
      } else {
        out.push(rel);
      }
    }
  }
  walk(dir, '');
  return out.sort();
}

export function listDirsRecursive(dir) {
  const out = [];
  function walk(cur) {
    out.push(cur);
    for (const entry of fs.readdirSync(cur, { withFileTypes: true })) {
      if (entry.isDirectory()) {
        walk(path.join(cur, entry.name));
      }
    }
  }
  walk(dir);
  return out;
}

export function stageCorpusWithFixture(fixtureName, destDir) {
  fs.mkdirSync(destDir, { recursive: true });
  fs.cpSync(SEED_CORPUS_DIR, destDir, { recursive: true });
  if (fixtureName) {
    const fixtureDir = path.join(FIXTURES_DIR, fixtureName);
    assert.ok(fs.existsSync(fixtureDir), `Fixture does not exist: ${fixtureDir}`);
    fs.cpSync(fixtureDir, destDir, { recursive: true });
  }
}

export function runCorpusCiCommands(corpusRoot, outDir, cliBin = getReleaseCliBin()) {
  fs.mkdirSync(outDir, { recursive: true });

  const validateRes = runCmd(cliBin, ['validate', '--root', corpusRoot]);
  const summaryPath = path.join(outDir, 'validation-summary.txt');
  const errorsPath = path.join(outDir, 'validation-errors.txt');
  fs.writeFileSync(summaryPath, validateRes.stdout, 'utf8');
  fs.writeFileSync(errorsPath, validateRes.stderr, 'utf8');

  const jsonRes = runCmd(cliBin, ['validate', '--root', corpusRoot, '--json']);
  const reportPath = path.join(outDir, 'validation-report.json');
  fs.writeFileSync(reportPath, jsonRes.stdout, 'utf8');

  const statsRes = runCmd(cliBin, ['stats', '--root', corpusRoot, '--json']);
  const statsPath = path.join(outDir, 'corpus-stats.json');
  fs.writeFileSync(statsPath, statsRes.stdout, 'utf8');

  const validateExit =
    validateRes.status !== 0
      ? validateRes.status
      : jsonRes.status !== 0
        ? jsonRes.status
        : statsRes.status;

  const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));
  const stats = JSON.parse(fs.readFileSync(statsPath, 'utf8'));

  return {
    validateExit,
    validateCliStatus: validateRes.status,
    jsonCliStatus: jsonRes.status,
    statsCliStatus: statsRes.status,
    summaryText: validateRes.stdout.trim(),
    errorsText: validateRes.stderr.trim(),
    report,
    stats,
  };
}

export function formatCorpusCiPrReport({ validateExit, report, stats, summaryText, errorsText }) {
  const marker = '<!-- worldtree-corpus-ci-report -->';
  const passed = String(validateExit) === '0' && report && report.ok === true;
  const statusBadge = passed ? 'PASS ✅' : 'FAIL ❌';

  const lines = [
    marker,
    `## WorldTree Corpus CI Validation: ${statusBadge}`,
    '',
  ];

  if (report && stats) {
    const cycles = report.dag && report.dag.cycles ? report.dag.cycles : [];
    const issues = report.validation && report.validation.issues ? report.validation.issues : [];
    const errCount = report.validation ? report.validation.errorCount : 0;
    const warnCount = report.validation ? report.validation.warningCount : 0;
    const redLinks = report.dag && report.dag.redLinks ? report.dag.redLinks : [];

    lines.push('| Metric | Value |');
    lines.push('| --- | --- |');
    lines.push(`| Concept Cards | ${stats.totalConcepts} (Anchors: ${stats.anchorCount}) |`);
    lines.push(`| Logic Cards | ${stats.totalLogicCards} |`);
    lines.push(`| Max Topological Depth | L${stats.maxDepth} |`);
    lines.push(`| Unresolved Red-Links | ${redLinks.length} |`);
    lines.push(`| Detected Cycles | ${cycles.length} |`);
    lines.push(`| Blocking Errors / Style Warnings | ${errCount} / ${warnCount} |`);
    lines.push(`| Exportable Samples | ${stats.mergedSamples} (~${stats.estimatedTokens} tokens) |`);
    lines.push('');

    if (cycles.length > 0) {
      lines.push('### Detected Dependency Cycles');
      for (const c of cycles) {
        lines.push(`- \`${c.pathDisplay || c.path?.join(' -> ') || 'cycle'}\``);
      }
      lines.push('');
    }

    const blocking = issues.filter((i) => i.severity === 'error');
    if (blocking.length > 0) {
      lines.push('### Blocking Validation Errors');
      for (const issue of blocking.slice(0, 20)) {
        lines.push(`- **[${issue.code}]** \`${issue.cardTitle}\`: ${issue.message}`);
      }
      lines.push('');
    }
  }

  if (summaryText) {
    lines.push('<details><summary>CLI Output</summary>\n\n```text');
    lines.push(summaryText);
    if (errorsText) {
      lines.push('');
      lines.push(errorsText);
    }
    lines.push('```\n\n</details>');
  }

  return lines.join('\n');
}

export function validateJsonlMessagesFile(filePath, minLines = 1) {
  assert.ok(fs.existsSync(filePath), `Missing JSONL file: ${filePath}`);
  const lines = fs
    .readFileSync(filePath, 'utf8')
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  assert.ok(lines.length >= minLines, `Expected >= ${minLines} lines in ${filePath}, got ${lines.length}`);
  for (const [idx, line] of lines.entries()) {
    const parsed = JSON.parse(line);
    assert.ok(Array.isArray(parsed.messages), `Line ${idx + 1} in ${filePath} missing messages array`);
    assert.ok(parsed.messages.length >= 2, `Line ${idx + 1} in ${filePath} should have >= 2 turns`);
    for (const msg of parsed.messages) {
      assert.ok(
        msg.role === 'system' || msg.role === 'user' || msg.role === 'assistant',
        `Unexpected role ${msg.role} in ${filePath}`
      );
      assert.equal(typeof msg.content, 'string');
      assert.ok(msg.content.trim().length > 0, `Empty message content in ${filePath}`);
    }
  }
  return lines.length;
}

export function findRustupBinary() {
  const candidates = ['/usr/bin/rustup', path.join(os.homedir(), '.cargo/bin/rustup')];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  const which = runCmd('which', ['rustup']);
  if (which.status === 0 && which.stdout.trim()) {
    return which.stdout.trim().split('\n')[0];
  }
  return null;
}

export function validateXmlWellFormed(xmlText) {
  const cleaned = xmlText
    .replace(/<\?[\s\S]*?\?>/g, '')
    .replace(/<!--[\s\S]*?-->/g, '');
  const tagRegex = /<\/?([A-Za-z_][\w:.-]*)(?:\s[^<>]*?)?\s*(\/?)>/g;
  const stack = [];
  let match;
  let tagCount = 0;
  while ((match = tagRegex.exec(cleaned)) !== null) {
    tagCount += 1;
    const full = match[0];
    const name = match[1];
    const selfClosing = match[2] === '/';
    const isClosing = full.startsWith('</');
    if (isClosing) {
      const top = stack.pop();
      assert.equal(top, name, `Mismatched XML closing tag </${name}>, expected </${top}>`);
    } else if (!selfClosing) {
      stack.push(name);
    }
  }
  assert.ok(tagCount > 0, 'Expected XML to contain elements');
  assert.equal(stack.length, 0, `Unclosed XML tags remaining: ${stack.join(', ')}`);
}
