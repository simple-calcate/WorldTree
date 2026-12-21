export type EditorSyncMode = 'form' | 'markdown' | 'diff';

export function shouldRefreshMarkdownSource(params: {
  mode: EditorSyncMode;
  isLocalTextareaEdit: boolean;
  idChanged: boolean;
  externalChanged: boolean;
}): boolean {
  if (params.isLocalTextareaEdit) {
    return false;
  }
  if (params.mode !== 'markdown') {
    return true;
  }
  return params.externalChanged || params.idChanged;
}

export function checkCardIdCollision(params: {
  activeId: string;
  candidateId: string;
  existingCards: ReadonlyArray<{ id: string }>;
}): string | null {
  const trimmed = params.candidateId.trim();
  if (!trimmed || trimmed === params.activeId) {
    return null;
  }
  return params.existingCards.some((c) => c.id === trimmed) ? trimmed : null;
}

export function resolveMarkdownCardIdEdit<T extends { id: string }>(params: {
  activeId: string;
  parsed: T;
  existingCards: ReadonlyArray<{ id: string }>;
}): {
  nextCard: T;
  collidingId: string | null;
} {
  const candidateId = params.parsed.id.trim() || params.activeId;
  const collidingId = checkCardIdCollision({
    activeId: params.activeId,
    candidateId,
    existingCards: params.existingCards,
  });

  if (collidingId) {
    return {
      nextCard: { ...params.parsed, id: params.activeId },
      collidingId,
    };
  }

  return {
    nextCard: { ...params.parsed, id: candidateId },
    collidingId: null,
  };
}
