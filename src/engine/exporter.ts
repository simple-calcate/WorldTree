import { extractBracketLinks } from './parser';
import {
  DIALOGUE_TYPE_LABELS,
  LOGIC_CATEGORY_LABELS,
  type ConceptCard,
  type DagReport,
  type ExportDatasetBundle,
  type JsonlTrainingSample,
  type LogicCard,
  type ValidationReport,
} from './types';

const SYSTEM_PROMPT_CONCEPT =
  '你是一名严谨的认知概念分析助手。回答时保持直白、字面、操作性表述，避免空洞比喻与情绪化标签，严格依据概念定义、适用边界与可观测后果作答。';

const SYSTEM_PROMPT_LOGIC =
  '你是一名严谨的逻辑推理助手。解题时必须严格依据已知前提与概念定义，显式展开分步推导过程，最后给出清晰结论。';

function stripBracketsForNaturalText(text: string): string {
  return text.replace(/\[\[([^[\]|]+)(?:\|([^[\]]+))?\]\]/g, (_, target, display) =>
    (display || target).trim()
  );
}

function estimateTokens(text: string): number {
  if (!text) return 0;
  // Approximate tokenizer heuristic: ~1.35 tokens per CJK char, ~0.3 tokens per ASCII char
  let cjk = 0;
  let other = 0;
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    if (code >= 0x4e00 && code <= 0x9fff) {
      cjk += 1;
    } else {
      other += 1;
    }
  }
  return Math.round(cjk * 1.35 + other * 0.28);
}

function deterministicShuffle<T>(items: T[], seed = 20261129): T[] {
  const arr = [...items];
  let state = seed >>> 0;
  const nextRand = () => {
    state = (state * 1664525 + 1013904223) >>> 0;
    return state / 0xffffffff;
  };
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(nextRand() * (i + 1));
    [arr[i], arr[j]] = [arr[j], arr[i]];
  }
  return arr;
}

export function buildExportDatasets(
  concepts: ConceptCard[],
  logicCards: LogicCard[],
  dagReport: DagReport,
  validation: ValidationReport
): ExportDatasetBundle {
  const validConcepts = concepts.filter((card) => {
    const cardIssues = validation.byCardId[card.id] || [];
    return !cardIssues.some((i) => i.severity === 'error');
  });

  const validLogicCards = logicCards.filter((card) => {
    const cardIssues = validation.byCardId[card.id] || [];
    return !cardIssues.some((i) => i.severity === 'error');
  });

  const qaSamples: JsonlTrainingSample[] = [];
  const dialogueSamples: JsonlTrainingSample[] = [];
  const logicSamples: JsonlTrainingSample[] = [];
  let totalDialogueTurns = 0;

  for (const card of validConcepts) {
    const cleanDef = stripBracketsForNaturalText(card.definition.trim());
    const deps = extractBracketLinks(card.definition);
    const depLine =
      deps.length > 0 ? `\n\n依赖的底层概念：${deps.join('、')}。` : '';
    const anchorLine =
      card.status === 'anchor' && card.anchorCriterion.trim()
        ? `\n\n可观测判据：${stripBracketsForNaturalText(card.anchorCriterion.trim())}`
        : '';

    const exampleLines = card.examples
      .filter((ex) => ex.content.trim())
      .map((ex) => {
        const tag = ex.kind === 'positive' ? '正例' : '反例';
        const reason = ex.reason.trim()
          ? `（原因：${stripBracketsForNaturalText(ex.reason.trim())}）`
          : '';
        return `- ${tag}：${stripBracketsForNaturalText(ex.content.trim())}${reason}`;
      });

    const boundaryBlock =
      exampleLines.length > 0 ? `\n\n边界与例证：\n${exampleLines.join('\n')}` : '';

    // Sample 1: Direct plain definition + boundaries
    qaSamples.push({
      messages: [
        { role: 'system', content: SYSTEM_PROMPT_CONCEPT },
        {
          role: 'user',
          content: `请用直白、无默认比喻的操作性语言定义「${card.title}」，并说明它的适用边界。`,
        },
        {
          role: 'assistant',
          content: `${card.title}是指：${cleanDef}${depLine}${anchorLine}${boundaryBlock}`,
        },
      ],
      metadata: {
        source_type: 'concept_qa',
        card_id: card.id,
        card_title: card.title,
        subtype: 'definition_and_boundary',
      },
    });

    // Sample 2: Negative counterexample discrimination QA if counterexamples exist
    const negExamples = card.examples.filter((e) => e.kind === 'negative' && e.content.trim());
    if (negExamples.length > 0) {
      const firstNeg = negExamples[0];
      qaSamples.push({
        messages: [
          { role: 'system', content: SYSTEM_PROMPT_CONCEPT },
          {
            role: 'user',
            content: `以下情况属于「${card.title}」吗？请依据定义判定：「${stripBracketsForNaturalText(firstNeg.content.trim())}」`,
          },
          {
            role: 'assistant',
            content: `不属于「${card.title}」。按定义，「${card.title}」是指：${cleanDef}。该案例${
              firstNeg.reason.trim()
                ? `的问题在于：${stripBracketsForNaturalText(firstNeg.reason.trim())}。`
                : '未能满足定义的核心构成条件。'
            }`,
          },
        ],
        metadata: {
          source_type: 'concept_qa',
          card_id: card.id,
          card_title: card.title,
          subtype: 'counterexample_check',
        },
      });
    }

    // Multi-turn recursive dialogues
    for (const branch of card.dialogues) {
      const validTurns = branch.turns.filter((t) => t.content.trim().length > 0);
      if (validTurns.length < 2) continue;
      totalDialogueTurns += validTurns.length;

      dialogueSamples.push({
        messages: [
          {
            role: 'system',
            content: `${SYSTEM_PROMPT_CONCEPT} 当前围绕概念「${card.title}」展开「${DIALOGUE_TYPE_LABELS[branch.type]}」推演。`,
          },
          ...validTurns.map((t) => ({
            role: t.role,
            content: stripBracketsForNaturalText(t.content.trim()),
          })),
        ],
        metadata: {
          source_type: 'recursive_dialogue',
          card_id: card.id,
          card_title: card.title,
          subtype: branch.type,
        },
      });
    }
  }

  // Logic & Complex Reasoning CoT Samples
  for (const lCard of validLogicCards) {
    const cleanPremise = stripBracketsForNaturalText(lCard.premise.trim());
    const formattedSteps = lCard.steps
      .filter((s) => s.trim())
      .map((s, idx) => `${idx + 1}. ${stripBracketsForNaturalText(s.trim())}`)
      .join('\n');
    const cleanConclusion = stripBracketsForNaturalText(lCard.conclusion.trim());

    logicSamples.push({
      messages: [
        {
          role: 'system',
          content: `${SYSTEM_PROMPT_LOGIC} 本题类型：${LOGIC_CATEGORY_LABELS[lCard.category]}。`,
        },
        {
          role: 'user',
          content: cleanPremise,
        },
        {
          role: 'assistant',
          content: `【分步推导】\n${formattedSteps}\n\n【结论】\n${cleanConclusion}`,
        },
      ],
      metadata: {
        source_type: 'logic_reasoning',
        card_id: lCard.id,
        card_title: lCard.title,
        subtype: lCard.category,
      },
    });
  }

  // Deduplicate by serialized messages payload and shuffle for merged dataset
  const dedupMap = new Map<string, JsonlTrainingSample>();
  for (const sample of [...qaSamples, ...dialogueSamples, ...logicSamples]) {
    const key = JSON.stringify(sample.messages);
    if (!dedupMap.has(key)) {
      dedupMap.set(key, sample);
    }
  }
  const mergedList = deterministicShuffle(Array.from(dedupMap.values()));

  const toJsonl = (list: JsonlTrainingSample[]) =>
    list.map((item) => JSON.stringify(item)).join('\n');

  const conceptsQaJsonl = toJsonl(qaSamples);
  const recursiveDialoguesJsonl = toJsonl(dialogueSamples);
  const logicReasoningJsonl = toJsonl(logicSamples);
  const datasetMergedJsonl = toJsonl(mergedList);

  const rawTextForTokens = mergedList
    .flatMap((s) => s.messages.map((m) => m.content))
    .join('\n');

  return {
    conceptsQaJsonl,
    recursiveDialoguesJsonl,
    logicReasoningJsonl,
    datasetMergedJsonl,
    stats: {
      totalConcepts: concepts.length,
      validConcepts: validConcepts.length,
      anchorCount: concepts.filter((c) => c.status === 'anchor').length,
      maxDepth: dagReport.maxDepth,
      redLinkCount: dagReport.redLinks.length,
      totalLogicCards: logicCards.length,
      validLogicCards: validLogicCards.length,
      totalDialogueTurns,
      qaSamples: qaSamples.length,
      dialogueSamples: dialogueSamples.length,
      logicSamples: logicSamples.length,
      mergedSamples: mergedList.length,
      estimatedTokens: estimateTokens(rawTextForTokens),
    },
  };
}
