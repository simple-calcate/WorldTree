import fs from 'fs';
import path from 'path';
import { buildDagReport } from '../src/engine/dagEngine';
import { buildExportDatasets } from '../src/engine/exporter';
import { parseConceptMarkdown, parseLogicMarkdown } from '../src/engine/parser';
import { validateCorpus } from '../src/engine/validator';

function loadDir(dir: string): Array<{ id: string; content: string }> {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .filter((file) => file.endsWith('.md'))
    .sort()
    .map((file) => ({
      id: file.replace(/\.md$/, ''),
      content: fs.readFileSync(path.join(dir, file), 'utf8'),
    }));
}

const root = process.cwd();
const conceptsDir = fs.existsSync(path.join(root, 'concepts'))
  ? path.join(root, 'concepts')
  : path.join(root, 'seed-corpus', 'concepts');
const logicDir = fs.existsSync(path.join(root, 'logic'))
  ? path.join(root, 'logic')
  : path.join(root, 'seed-corpus', 'logic');

const concepts = loadDir(conceptsDir).map(({ id, content }) => parseConceptMarkdown(content, id));
const logicCards = loadDir(logicDir).map(({ id, content }) => parseLogicMarkdown(content, id));

const dag = buildDagReport(concepts, logicCards);
const validation = validateCorpus(concepts, logicCards, dag);
const bundle = buildExportDatasets(concepts, logicCards, dag, validation);

console.log(`概念卡片: ${concepts.length} | 逻辑推理卡片: ${logicCards.length}`);
console.log(`最大拓扑深度: L${dag.maxDepth} | 待定义红链: ${dag.redLinks.length}`);
console.log(
  `校验结果: ${validation.errorCount} 个阻断错误, ${validation.warningCount} 条风格建议`
);
console.log(
  `可导出训练样本: ${bundle.stats.mergedSamples} 条 (约 ${bundle.stats.estimatedTokens} tokens)`
);

if (dag.cycles.length > 0) {
  console.error('\n❌ 检测到循环依赖：');
  for (const cyc of dag.cycles) {
    console.error(`  - ${cyc.pathDisplay}`);
  }
}

const errors = validation.issues.filter((i) => i.severity === 'error');
if (errors.length > 0) {
  console.error('\n❌ 发现阻断性校验错误：');
  for (const err of errors) {
    console.error(`  - [${err.cardTitle}] ${err.message}`);
  }
  process.exit(1);
}

console.log('\n✅ DAG 无环校验与卡片格式校验全部通过。');
