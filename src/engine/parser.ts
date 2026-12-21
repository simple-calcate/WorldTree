import { dump as yamlDump, load as yamlLoad } from 'js-yaml';
import type {
  BoundaryExample,
  ConceptCard,
  ConceptStatus,
  DialogueBranch,
  DialogueTurn,
  DialogueType,
  LogicCard,
  LogicCategory,
} from './types';

const VALID_DIALOGUE_TYPES: DialogueType[] = [
  'recursive_unpacking',
  'boundary_probe',
  'disambiguation',
  'de_labeling',
];

const VALID_LOGIC_CATEGORIES: LogicCategory[] = [
  'deduction',
  'induction_abduction',
  'causality',
  'fallacy',
  'concept_axiom_deduction',
];

export function extractBracketLinks(text: string): string[] {
  if (!text) return [];
  const matches = new Set<string>();
  const regex = /\[\[([^[\]]+)\]\]/g;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    const raw = match[1].trim();
    if (!raw) continue;
    // Support alias pipe syntax [[target|display]] gracefully
    const term = raw.split('|')[0].trim();
    if (term) matches.add(term);
  }
  return Array.from(matches);
}

export function slugifyTerm(term: string, prefix = ''): string {
  const cleaned = term
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9\u4e00-\u9fa5_-]+/g, '_')
    .replace(/^_+|_+$/g, '');

  if (/^[a-z0-9_-]+$/.test(cleaned) && cleaned.length > 0) {
    return prefix ? `${prefix}_${cleaned}` : cleaned;
  }

  // Deterministic readable fallback for Chinese titles so filenames stay ASCII-safe across OSes
  const map: Record<string, string> = {
    感知: 'perception',
    记忆: 'memory',
    行动: 'action',
    反馈: 'feedback',
    目标: 'goal',
    规则: 'rule',
    信息: 'information',
    信号: 'signal',
    模型: 'model',
    推理: 'reasoning',
    判断: 'judgment',
    误差: 'error_margin',
    条件: 'condition',
    概率: 'probability',
    主体: 'agent',
    知识: 'knowledge',
    人: 'person',
    环境: 'environment',
    经验: 'experience',
    稳定: 'stability',
    利用: 'utilization',
    变化: 'change',
    边界: 'boundary',
  };
  const trimmed = term.trim();
  if (map[trimmed]) {
    return prefix ? `${prefix}_${map[trimmed]}` : map[trimmed];
  }

  // Short deterministic hex hash of UTF-16 code units
  let hash = 0;
  for (let i = 0; i < trimmed.length; i++) {
    hash = (hash * 31 + trimmed.charCodeAt(i)) >>> 0;
  }
  const base = `term_${hash.toString(16).slice(0, 6)}`;
  return prefix ? `${prefix}_${base}` : base;
}

function escapeEmbeddedHeadings(text: string, includeH3 = false): string {
  return text
    .split('\n')
    .map((line) => {
      const trimmedBs = line.replace(/^\\+/, '');
      const isH2 = /^##[ \t]/.test(trimmedBs);
      const isH3 = includeH3 && /^###[ \t]/.test(trimmedBs);
      return isH2 || isH3 ? `\\${line}` : line;
    })
    .join('\n');
}

function unescapeEmbeddedHeadings(text: string, includeH3 = false): string {
  return text
    .split('\n')
    .map((line) => {
      if (line.startsWith('\\')) {
        const afterOne = line.slice(1);
        const trimmedBs = afterOne.replace(/^\\+/, '');
        const isH2 = /^##[ \t]/.test(trimmedBs);
        const isH3 = includeH3 && /^###[ \t]/.test(trimmedBs);
        if (isH2 || isH3) return afterOne;
      }
      return line;
    })
    .join('\n');
}

function splitFrontmatter(markdown: string): {
  meta: Record<string, unknown>;
  body: string;
} {
  const normalized = markdown.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n');
  if (normalized === '---') {
    throw new Error('YAML 头信息缺少闭合的 `---` 分隔线。');
  }
  if (!normalized.startsWith('---\n')) {
    return { meta: {}, body: normalized };
  }

  const rest = normalized.slice(4);
  if (rest === '---') {
    return { meta: {}, body: '' };
  }
  if (rest.startsWith('---\n')) {
    return { meta: {}, body: rest.slice(4) };
  }

  let searchFrom = 0;
  let yamlEnd = -1;
  let bodyStart = -1;
  while (true) {
    const pos = rest.indexOf('\n---', searchFrom);
    if (pos === -1) break;
    const after = rest.slice(pos + 4);
    if (after === '' || after.startsWith('\n')) {
      yamlEnd = pos;
      bodyStart = after.startsWith('\n') ? pos + 5 : pos + 4;
      break;
    }
    searchFrom = pos + 4;
  }

  if (yamlEnd === -1) {
    throw new Error('YAML 头信息缺少闭合的 `---` 分隔线。');
  }

  const yamlStr = rest.slice(0, yamlEnd);
  const body = rest.slice(bodyStart);
  if (!yamlStr.trim()) {
    return { meta: {}, body };
  }

  let parsed: unknown;
  try {
    parsed = yamlLoad(yamlStr);
  } catch (err) {
    throw new Error(
      `YAML 头信息格式有误：${err instanceof Error ? err.message : String(err)}`
    );
  }

  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error('YAML 头信息必须为键值对映射结构。');
  }

  return { meta: parsed as Record<string, unknown>, body };
}

function splitSections(body: string): Record<string, string> {
  const sections: Record<string, string> = {};
  const lines = body.split('\n');
  let currentHeading = '';
  let buffer: string[] = [];

  const flush = () => {
    if (currentHeading) {
      sections[currentHeading] = buffer.join('\n').trim();
    }
  };

  for (const line of lines) {
    const headingMatch = line.match(/^##\s+(.+)$/);
    if (headingMatch) {
      flush();
      currentHeading = headingMatch[1].trim();
      buffer = [];
    } else {
      buffer.push(line);
    }
  }
  flush();
  return sections;
}

function findSection(sections: Record<string, string>, keywords: string[]): string {
  for (const [heading, content] of Object.entries(sections)) {
    if (keywords.some((kw) => heading.includes(kw))) {
      return content;
    }
  }
  return '';
}

export function splitFirstTopLevelPipe(text: string): [string, string | null] {
  let depth = 0;
  let i = 0;
  while (i < text.length) {
    if (text[i] === '[' && text[i + 1] === '[') {
      depth += 1;
      i += 2;
      continue;
    }
    if (depth > 0 && text[i] === ']' && text[i + 1] === ']') {
      depth -= 1;
      i += 2;
      continue;
    }
    if (depth === 0 && text[i] === '|') {
      return [text.slice(0, i), text.slice(i + 1)];
    }
    i += 1;
  }
  return [text, null];
}

function parseExamples(sectionText: string): BoundaryExample[] {
  if (!sectionText) return [];
  const examples: BoundaryExample[] = [];
  const lines = sectionText.split('\n');

  lines.forEach((line, index) => {
    const trimmed = line.trim();
    if (!trimmed.startsWith('-')) return;
    const body = trimmed.replace(/^-\s*/, '');
    let kind: 'positive' | 'negative' = 'negative';
    let rest = body;

    if (/^\[正例\]/.test(rest)) {
      kind = 'positive';
      rest = rest.replace(/^\[正例\]\s*/, '');
    } else if (/^\[反例\]/.test(rest)) {
      kind = 'negative';
      rest = rest.replace(/^\[反例\]\s*/, '');
    }

    const [rawContent, rawReasonOpt] = splitFirstTopLevelPipe(rest);
    const content = rawContent.trim();
    const rawReason = (rawReasonOpt ?? '').trim();
    const reason = rawReason.replace(/^原因[:：]\s*/, '').trim();

    if (content || reason) {
      examples.push({
        id: `ex_${index}_${Math.abs(content.length * 17 + index)}`,
        kind,
        content,
        reason,
      });
    }
  });

  return examples;
}

function parseDialogues(sectionText: string): DialogueBranch[] {
  if (!sectionText) return [];
  const branches: DialogueBranch[] = [];
  const lines = sectionText.split('\n');
  let current: DialogueBranch | null = null;

  const pushCurrent = () => {
    if (current) {
      branches.push(current);
    }
  };

  lines.forEach((line, idx) => {
    const trimmed = line.trim();
    const branchMatch = trimmed.match(/^###\s+(.+)$/);
    if (branchMatch) {
      pushCurrent();
      const rawHeader = branchMatch[1].trim();
      const [leftPart, rightPart] = rawHeader.split('|').map((s) => s.trim());
      const title = leftPart.replace(/^分支[:：]\s*/, '').trim() || '追问分支';
      let type: DialogueType = 'boundary_probe';
      if (rightPart) {
        const typeMatch = rightPart.match(/type[:：]\s*([a-z_]+)/i);
        if (typeMatch && VALID_DIALOGUE_TYPES.includes(typeMatch[1] as DialogueType)) {
          type = typeMatch[1] as DialogueType;
        }
      }
      current = {
        id: `br_${branches.length}_${idx}`,
        title,
        type,
        turns: [],
      };
      return;
    }

    const turnMatch = trimmed.match(/^-\s+\*\*(U|A)\*\*[:：]\s*(.*)$/i);
    if (turnMatch) {
      if (!current) {
        current = {
          id: `br_default_${idx}`,
          title: '默认追问',
          type: 'boundary_probe',
          turns: [],
        };
      }
      const role: 'user' | 'assistant' = turnMatch[1].toUpperCase() === 'U' ? 'user' : 'assistant';
      current.turns.push({
        id: `turn_${current.turns.length}_${idx}`,
        role,
        content: unescapeEmbeddedHeadings(turnMatch[2].trim(), true),
      });
    } else if (current && current.turns.length > 0 && trimmed) {
      // Append continuation lines to the previous turn (including `# ...` lines)
      const last = current.turns[current.turns.length - 1];
      last.content = `${last.content}\n${unescapeEmbeddedHeadings(trimmed, true)}`;
    }
  });

  pushCurrent();
  return branches;
}

export function parseConceptMarkdown(markdown: string, fallbackId = 'untitled'): ConceptCard {
  const { meta, body } = splitFrontmatter(markdown);
  const sections = splitSections(body);

  const id = typeof meta.id === 'string' && meta.id.trim() ? meta.id.trim() : fallbackId;
  const title = typeof meta.title === 'string' && meta.title.trim() ? meta.title.trim() : id;
  const status: ConceptStatus = meta.status === 'anchor' ? 'anchor' : 'active';
  const aliases = Array.isArray(meta.aliases)
    ? meta.aliases.map((item) => String(item).trim()).filter(Boolean)
    : [];

  const definition = unescapeEmbeddedHeadings(findSection(sections, ['直白定义', '定义']));
  const rawAnchor = unescapeEmbeddedHeadings(findSection(sections, ['观测判据', '操作性判据']));
  const anchorCriterion = /^（.*）$/.test(rawAnchor.trim()) ? '' : rawAnchor;
  const examples = parseExamples(findSection(sections, ['边界与反例', '正反例', '边界']));
  const dialogues = parseDialogues(findSection(sections, ['追问与推演', '追问', '对话']));

  return {
    id,
    title,
    status,
    aliases,
    definition,
    anchorCriterion,
    examples,
    dialogues,
    rawMarkdown: markdown.replace(/\r\n/g, '\n'),
  };
}

export function serializeConceptMarkdown(card: ConceptCard): string {
  const frontmatterObj: Record<string, unknown> = {
    id: card.id.trim() || slugifyTerm(card.title),
    title: card.title.trim(),
    status: card.status,
    aliases: card.aliases.map((a) => a.trim()).filter(Boolean),
  };

  const frontmatter = yamlDump(frontmatterObj, { lineWidth: -1 }).trim();

  const lines: string[] = [
    '---',
    frontmatter,
    '---',
    '',
    '## 直白定义',
    escapeEmbeddedHeadings(card.definition.trim()),
    '',
    '## 观测判据',
    escapeEmbeddedHeadings(
      card.anchorCriterion.trim() ||
        (card.status === 'anchor' ? '' : '（活跃概念，向下拆解至观测锚点即可）')
    ),
    '',
    '## 边界与反例',
  ];

  if (card.examples.length > 0) {
    for (const ex of card.examples) {
      const tag = ex.kind === 'positive' ? '[正例]' : '[反例]';
      const reasonPart = ex.reason.trim() ? ` | 原因：${ex.reason.trim()}` : '';
      lines.push(`- ${tag} ${ex.content.trim()}${reasonPart}`);
    }
  }

  lines.push('', '## 追问与推演');

  for (const branch of card.dialogues) {
    lines.push(`### 分支：${branch.title.trim() || '未命名追问'} | type: ${branch.type}`);
    for (const turn of branch.turns) {
      const roleTag = turn.role === 'user' ? 'U' : 'A';
      lines.push(`- **${roleTag}**: ${escapeEmbeddedHeadings(turn.content.trim(), true)}`);
    }
    lines.push('');
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

export function parseLogicMarkdown(markdown: string, fallbackId = 'logic_untitled'): LogicCard {
  const { meta, body } = splitFrontmatter(markdown);
  const sections = splitSections(body);

  const id = typeof meta.id === 'string' && meta.id.trim() ? meta.id.trim() : fallbackId;
  const title = typeof meta.title === 'string' && meta.title.trim() ? meta.title.trim() : id;
  const rawCategory = typeof meta.category === 'string' ? meta.category.trim() : '';
  const category: LogicCategory = VALID_LOGIC_CATEGORIES.includes(rawCategory as LogicCategory)
    ? (rawCategory as LogicCategory)
    : 'concept_axiom_deduction';

  const relatedConcepts = Array.isArray(meta.related_concepts)
    ? meta.related_concepts.map((item) => String(item).trim()).filter(Boolean)
    : [];

  const premise = unescapeEmbeddedHeadings(findSection(sections, ['题目与前提', '前提', '题目']));
  const rawSteps = findSection(sections, ['分步推导', '推导步骤', '推导']);
  const steps = rawSteps
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) =>
      unescapeEmbeddedHeadings(
        line.replace(/^\d+[\.、]\s*/, '').replace(/^-\s*/, '').trim(),
        false
      )
    )
    .filter(Boolean);

  const conclusion = unescapeEmbeddedHeadings(findSection(sections, ['结论']));

  return {
    id,
    title,
    category,
    relatedConcepts,
    premise,
    steps,
    conclusion,
    rawMarkdown: markdown.replace(/\r\n/g, '\n'),
  };
}

export function serializeLogicMarkdown(card: LogicCard): string {
  const frontmatterObj: Record<string, unknown> = {
    id: card.id.trim() || slugifyTerm(card.title, 'logic'),
    title: card.title.trim(),
    category: card.category,
    related_concepts: card.relatedConcepts.map((c) => c.trim()).filter(Boolean),
  };

  const frontmatter = yamlDump(frontmatterObj, { lineWidth: -1 }).trim();

  const lines: string[] = [
    '---',
    frontmatter,
    '---',
    '',
    '## 题目与前提',
    escapeEmbeddedHeadings(card.premise.trim()),
    '',
    '## 分步推导',
  ];

  card.steps.forEach((step, idx) => {
    const cleaned = step.trim();
    if (cleaned) {
      lines.push(`${idx + 1}. ${escapeEmbeddedHeadings(cleaned)}`);
    }
  });

  lines.push('', '## 结论', escapeEmbeddedHeadings(card.conclusion.trim()));

  return `${lines.join('\n').trimEnd()}\n`;
}
