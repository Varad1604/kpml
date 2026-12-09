const prefix = 'kpmpl.workflow-draft.v1:';

export function workflowDraftKey(userId: string, workflow: 'receiving' | 'qc', visitId = 'new'): string {
  return `${prefix}${encodeURIComponent(userId)}:${workflow}:${encodeURIComponent(visitId)}`;
}

export function readWorkflowDraft<T>(key: string): T | null {
  const raw = window.localStorage.getItem(key);
  return raw === null ? null : JSON.parse(raw) as T;
}

export function writeWorkflowDraft(key: string, value: unknown): void {
  window.localStorage.setItem(key, JSON.stringify(value));
}

export function removeWorkflowDraft(key: string): void {
  window.localStorage.removeItem(key);
}

export function clearWorkflowDrafts(): void {
  for (let index = window.localStorage.length - 1; index >= 0; index--) {
    const key = window.localStorage.key(index);
    if (key?.startsWith(prefix)) window.localStorage.removeItem(key);
  }
}
