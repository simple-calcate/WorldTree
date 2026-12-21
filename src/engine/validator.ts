import { extractBracketLinks } from './parser';
import type {
  ConceptCard,
  DagReport,
  LogicCard,
  ValidationIssue,
  ValidationReport,
} from './types';

const METAPHOR_PATTERN =
  /好比|就像|宛如|如同|仿佛|打个比方|犹如|犹如一座|可以说是一把/g;

const BUZZWORD_PATTERNS: Array<{ pattern: RegExp; label: string }> = [
  {
    pattern: /众所周知|显而易见|毋庸置疑|绝对正确|本质上就是|终极真理|万物之灵/g,
    label: '空洞断言或宏大标签',
  },
  {
    pattern: /赋能|抓手|生态闭环|底层逻辑|顶层设计|反动|愚昧|高贵|低贱/g,
    label: '情绪化标签或空洞黑话',
  },
];

const QUOTED_SPAN_RE = /“[^”]*”|「[^」]*」|『[^』]*』|"[^"]*"/g;

export function stripQuotedSpans(text: string): string {
  return text.replace(QUOTED_SPAN_RE, ' ');
}

function checkStyleText(
  text: string,
  stripQuotes: boolean,
  cardType: 'concept' | 'logic',
  cardId: string,
  cardTitle: string,
  issueKey: string,
  fieldTag: string,
  metaphorPrefix: string,
  buzzwordPrefix: string,
  pushIssue: (issue: ValidationIssue) => void
) {
  if (!text.trim()) return;
  const inspected = stripQuotes ? stripQuotedSpans(text) : text;

  for (const metaphorMatch of inspected.matchAll(METAPHOR_PATTERN)) {
    const matched = metaphorMatch[0];
    pushIssue({
      id: `${issueKey}_style_metaphor_${fieldTag}_${matched}`,
      cardType,
      cardId,
      cardTitle,
      severity: 'warning',
      code: 'STYLE_METAPHOR',
      message: `${metaphorPrefix}比喻性修辞用词「${matched}」。`,
      suggestion: '内容红线要求无默认比喻，请改为直白、字面、功能性或操作性描述。',
    });
  }

  BUZZWORD_PATTERNS.forEach((rule, idx) => {
    for (const m of inspected.matchAll(rule.pattern)) {
      const matched = m[0];
      pushIssue({
        id: `${issueKey}_style_buzzword_${fieldTag}_${idx}_${matched}`,
        cardType,
        cardId,
        cardTitle,
        severity: 'warning',
        code: 'STYLE_BUZZWORD',
        message: `${buzzwordPrefix}${rule.label}「${matched}」。`,
        suggestion: '请剥离情绪化标签与空洞术语，只保留构成要素、作用机制与可观测后果。',
      });
    }
  });
}

export function validateCorpus(
  concepts: ConceptCard[],
  logicCards: LogicCard[],
  dagReport: DagReport
): ValidationReport {
  const issues: ValidationIssue[] = [];
  const byCardId: Record<string, ValidationIssue[]> = {};
  const seenIssueIds = new Set<string>();

  const pushIssue = (issue: ValidationIssue) => {
    if (seenIssueIds.has(issue.id)) return;
    seenIssueIds.add(issue.id);
    issues.push(issue);
    if (!byCardId[issue.cardId]) byCardId[issue.cardId] = [];
    byCardId[issue.cardId].push(issue);
  };

  // Check duplicate IDs & titles
  const seenConceptIds = new Set<string>();
  const seenConceptTitles = new Set<string>();

  concepts.forEach((card, cIdx) => {
    const issueKey = card.id.trim() ? card.id : `__empty_concept_${cIdx}`;

    if (!card.id.trim()) {
      pushIssue({
        id: `${issueKey}_missing_id`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title.trim() || '未命名概念',
        severity: 'error',
        code: 'MISSING_ID',
        message: '概念卡片缺少文件标识（ID）。',
        suggestion: '请填写英文或拼音下划线 ID（例如 knowledge）。',
      });
    } else if (seenConceptIds.has(card.id)) {
      pushIssue({
        id: `${issueKey}_dup_id`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'error',
        code: 'DUPLICATE_ID',
        message: `概念 ID "${card.id}" 与其他卡片重复。`,
        suggestion: '请修改为唯一的英文标识，避免文件覆盖。',
      });
    } else {
      seenConceptIds.add(card.id);
    }

    const cleanTitle = card.title.trim();
    if (!cleanTitle) {
      pushIssue({
        id: `${issueKey}_missing_title`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.id,
        severity: 'error',
        code: 'MISSING_TITLE',
        message: '概念卡片缺少名称（标题）。',
      });
    } else if (seenConceptTitles.has(cleanTitle)) {
      pushIssue({
        id: `${issueKey}_dup_title`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: cleanTitle,
        severity: 'error',
        code: 'DUPLICATE_TITLE',
        message: `概念名称「${cleanTitle}」在语料库中已存在。`,
        suggestion: '请合并至已有卡片，或为该概念起更具区分度的名称。',
      });
    } else {
      seenConceptTitles.add(cleanTitle);
    }

    // 1. Plain definition required
    if (!card.definition.trim()) {
      pushIssue({
        id: `${issueKey}_empty_def`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'error',
        code: 'EMPTY_DEFINITION',
        message: '缺少必填的「直白定义」。',
        suggestion: '请用字面、可操作语言描述构成要素与机制，并用 [[词条]] 标记依赖概念。',
      });
    }

    // 2. Cycle check (FATAL ERROR)
    if (dagReport.cyclicNodeIds.has(card.id)) {
      const relevantCycles = dagReport.cycles.filter((c) => c.nodeIds.includes(card.id));
      for (const cyc of relevantCycles) {
        pushIssue({
          id: `${issueKey}_cycle_${cyc.pathDisplay}`,
          cardType: 'concept',
          cardId: card.id,
          cardTitle: card.title,
          severity: 'error',
          code: 'CIRCULAR_DEPENDENCY',
          message: `检测到循环定义闭环：${cyc.pathDisplay}`,
          suggestion: '严禁互相循环定义。请移除形成闭环的 [[...]] 引用，改用更底层的无环概念或观测锚点。',
        });
      }
    }

    // 3. Anchor criterion required when status === 'anchor'
    if (card.status === 'anchor' && !card.anchorCriterion.trim()) {
      pushIssue({
        id: `${issueKey}_missing_anchor_criterion`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'error',
        code: 'MISSING_ANCHOR_CRITERION',
        message: '该概念已标记为「观测锚点」，必须填写可检验的操作性观测判据。',
        suggestion: '请写明具体的观测动作、测量口径或二元核验方法。',
      });
    }

    if (card.status === 'anchor' && extractBracketLinks(card.definition).length > 0) {
      pushIssue({
        id: `${issueKey}_anchor_has_deps`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'warning',
        code: 'ANCHOR_HAS_DEPENDENCIES',
        message: '观测锚点通常不再依赖其他概念，当前定义中仍包含 [[...]] 依赖引用。',
        suggestion: '若仍需依赖其他词条，建议状态切换为「活跃概念」以让系统自动计算深度。',
      });
    }

    // 4. Mandatory boundary & counterexamples
    const validExamples = card.examples.filter((ex) => ex.content.trim().length > 0);
    if (validExamples.length === 0) {
      pushIssue({
        id: `${issueKey}_missing_boundary`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'error',
        code: 'MISSING_BOUNDARY',
        message: '缺少「边界与反例」条目（至少需要 1 条正例或反例）。',
        suggestion: '建议优先补充 1 条「反例」，明确指出什么情况不属于该概念及原因。',
      });
    } else if (!validExamples.some((ex) => ex.kind === 'negative')) {
      pushIssue({
        id: `${issueKey}_no_negative_example`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'warning',
        code: 'NO_COUNTEREXAMPLE',
        message: '当前仅包含正例，建议至少补充 1 条 [反例] 以划清适用边界。',
      });
    }

    // 5. Two-tier content style redlines across all concept fields
    checkStyleText(
      card.definition,
      false,
      'concept',
      card.id,
      card.title,
      issueKey,
      'def',
      '直白定义中出现疑似',
      '定义或判据中出现疑似',
      pushIssue
    );
    checkStyleText(
      card.anchorCriterion,
      false,
      'concept',
      card.id,
      card.title,
      issueKey,
      'anchor',
      '观测判据中出现疑似',
      '定义或判据中出现疑似',
      pushIssue
    );

    card.examples.forEach((ex, idx) => {
      if (ex.kind === 'positive') {
        checkStyleText(
          ex.content,
          false,
          'concept',
          card.id,
          card.title,
          issueKey,
          `ex_pos_c_${idx}`,
          '例证中出现疑似',
          '例证中出现疑似',
          pushIssue
        );
      } else {
        checkStyleText(
          ex.content,
          true,
          'concept',
          card.id,
          card.title,
          issueKey,
          `ex_neg_c_${idx}`,
          '例证中出现疑似',
          '例证中出现疑似',
          pushIssue
        );
      }
      checkStyleText(
        ex.reason,
        false,
        'concept',
        card.id,
        card.title,
        issueKey,
        `ex_reason_${idx}`,
        '例证中出现疑似',
        '例证中出现疑似',
        pushIssue
      );
    });

    card.dialogues.forEach((branch, bIdx) => {
      branch.turns.forEach((turn, tIdx) => {
        checkStyleText(
          turn.content,
          true,
          'concept',
          card.id,
          card.title,
          issueKey,
          `dlg_${bIdx}_${tIdx}`,
          '追问对话中出现疑似',
          '追问对话中出现疑似',
          pushIssue
        );
      });
    });

    // 6. Inform contributor about newly introduced Red Links
    const defLinks = extractBracketLinks(card.definition);
    const unresolved = defLinks.filter((term) => !dagReport.termToNodeId[term]);
    if (unresolved.length > 0) {
      pushIssue({
        id: `${issueKey}_new_redlinks`,
        cardType: 'concept',
        cardId: card.id,
        cardTitle: card.title,
        severity: 'info',
        code: 'INTRODUCES_REDLINKS',
        message: `引入了 ${unresolved.length} 个待定义红链词条：${unresolved.map((t) => `[[${t}]]`).join('、')}`,
        suggestion: '允许正常提交；这些词条将自动进入「红链任务池」供协作者认领完善。',
      });
    }
  });

  // Validate Logic Cards
  const seenLogicIds = new Set<string>();
  logicCards.forEach((lCard, lIdx) => {
    const issueKey = lCard.id.trim() ? lCard.id : `__empty_logic_${lIdx}`;

    if (!lCard.id.trim()) {
      pushIssue({
        id: `${issueKey}_logic_missing_id`,
        cardType: 'logic',
        cardId: lCard.id,
        cardTitle: lCard.title.trim() || '未命名推理题',
        severity: 'error',
        code: 'LOGIC_MISSING_ID',
        message: '逻辑推理卡片缺少唯一 ID。',
      });
    } else if (seenLogicIds.has(lCard.id)) {
      pushIssue({
        id: `${issueKey}_logic_dup_id`,
        cardType: 'logic',
        cardId: lCard.id,
        cardTitle: lCard.title,
        severity: 'error',
        code: 'LOGIC_DUPLICATE_ID',
        message: `逻辑卡片 ID "${lCard.id}" 重复。`,
      });
    } else {
      seenLogicIds.add(lCard.id);
    }

    if (!lCard.premise.trim()) {
      pushIssue({
        id: `${issueKey}_logic_empty_premise`,
        cardType: 'logic',
        cardId: lCard.id,
        cardTitle: lCard.title,
        severity: 'error',
        code: 'LOGIC_EMPTY_PREMISE',
        message: '缺少「题目与前提」内容。',
      });
    }

    const nonEmptySteps = lCard.steps.filter((s) => s.trim().length > 0);
    if (nonEmptySteps.length < 2) {
      pushIssue({
        id: `${issueKey}_logic_few_steps`,
        cardType: 'logic',
        cardId: lCard.id,
        cardTitle: lCard.title,
        severity: 'error',
        code: 'LOGIC_INSUFFICIENT_STEPS',
        message: '「分步推导」至少需要 2 个显式推理步骤，不可跳步直接给结论。',
      });
    }

    if (!lCard.conclusion.trim()) {
      pushIssue({
        id: `${issueKey}_logic_empty_conclusion`,
        cardType: 'logic',
        cardId: lCard.id,
        cardTitle: lCard.title,
        severity: 'error',
        code: 'LOGIC_EMPTY_CONCLUSION',
        message: '缺少最终「结论」。',
      });
    }

    // Two-tier style checks on logic cards
    checkStyleText(
      lCard.premise,
      true,
      'logic',
      lCard.id,
      lCard.title,
      issueKey,
      'premise',
      '逻辑题目中出现疑似',
      '逻辑题目中出现疑似',
      pushIssue
    );
    lCard.steps.forEach((step, idx) => {
      checkStyleText(
        step,
        false,
        'logic',
        lCard.id,
        lCard.title,
        issueKey,
        `step_${idx}`,
        '逻辑推导中出现疑似',
        '逻辑推导中出现疑似',
        pushIssue
      );
    });
    checkStyleText(
      lCard.conclusion,
      false,
      'logic',
      lCard.id,
      lCard.title,
      issueKey,
      'conclusion',
      '逻辑推导中出现疑似',
      '逻辑推导中出现疑似',
      pushIssue
    );
  });

  const errorCount = issues.filter((i) => i.severity === 'error').length;
  const warningCount = issues.filter((i) => i.severity === 'warning').length;
  const infoCount = issues.filter((i) => i.severity === 'info').length;

  return {
    issues,
    byCardId,
    errorCount,
    warningCount,
    infoCount,
    canSubmit: errorCount === 0 && dagReport.cycles.length === 0,
  };
}
