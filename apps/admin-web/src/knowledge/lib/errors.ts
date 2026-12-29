export class ApiError extends Error {
  constructor(message: string, readonly status: number, readonly code: string, readonly affectedLinks?: Array<{ source_path: string; source_line: number; raw_target: string }>) {
    super(message)
    this.name = 'ApiError'
  }
}

export function isApiError(error: unknown): error is ApiError {
  return error instanceof ApiError || Boolean(error && typeof error === 'object' && 'code' in error && typeof (error as { code?: unknown }).code === 'string')
}

/** Text for the person using the wiki; `t` translates the failures they can meet in normal use. */
export function formatKnowledgeError(error: unknown, t: (key: string) => string): string {
  const { code, kind, status } = (error ?? {}) as { code?: unknown; kind?: unknown; status?: unknown }
  if (code === 'not_found' || kind === 'not_found') return t('knowledgeV3.errorMissing')
  if (code === 'knowledge_unavailable') return t('knowledgeV3.errorUnavailable')
  // `fetch` rejects with a TypeError when no server answers; a proxy in front of it answers 5xx without a code.
  if (error instanceof TypeError || (typeof status === 'number' && code === `http_${status}` && status >= 500)) return t('knowledgeV3.errorOffline')
  return error instanceof Error ? error.message : 'Unknown error'
}
