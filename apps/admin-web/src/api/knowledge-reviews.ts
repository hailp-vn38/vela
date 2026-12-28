import { requestJson } from '@/api/client'

export type WikiReviewFinding = {
  kind: 'missing' | 'wrong' | 'misplaced' | 'contradiction'
  page: string
  quote: string
  detail: string
}

export type WikiReview = {
  source_rel_path: string
  sections_total: number | null
  sections_covered: number | null
  findings: WikiReviewFinding[]
}

const REVIEWS = '/api/admin/knowledge/reviews'

/** Reviews of ingested sources that the Wiki auto-flow could not settle on its own. */
export const knowledgeReviewsApi = {
  async list() { return (await requestJson<{ items: WikiReview[] }>(`${REVIEWS}?limit=100`)).items },
  async accept(source: string) { await requestJson(`${REVIEWS}/${encodeURIComponent(source)}/approve`, { method: 'POST' }) },
  async reject(source: string) { await requestJson(`${REVIEWS}/${encodeURIComponent(source)}/reject`, { method: 'POST' }) },
}
