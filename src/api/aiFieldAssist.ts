export type FieldAssistType =
  | 'concept_definition'
  | 'concept_anchor'
  | 'concept_examples'
  | 'concept_dialogue_branch'
  | 'concept_dialogue_reply'
  | 'logic_premise'
  | 'logic_steps'
  | 'logic_conclusion';

export async function requestFieldAssist<T>(
  field: FieldAssistType,
  payload: Record<string, unknown>
): Promise<T> {
  const res = await fetch('/api/ai/assist-field', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ field, payload }),
  });

  const data = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) {
    throw new Error(data.error || `AI 辅助生成失败（状态码 ${res.status}）`);
  }
  return data;
}
