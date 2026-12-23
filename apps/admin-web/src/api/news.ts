import { jsonRequest, requestJson, withQuery } from './client'
import type {
  NewsArticleDetail,
  NewsArticlePage,
  NewsFeedItem,
  NewsRun,
  NewsLlmProvider,
  NewsSettings,
  NewsSettingsPatch,
  NewsSource,
  NewsSourceInput,
  NewsSourcePatch,
  NewsTopic,
  NewsTopicInput,
  NewsTopicPatch,
} from './types/news'

const BASE = '/api/admin/news'

export interface NewsArticleQuery {
  topic?: string
  source?: number
  q?: string
  page?: number
}

export const newsApi = {
  articles(query: NewsArticleQuery = {}, signal?: AbortSignal) {
    return requestJson<NewsArticlePage>(withQuery(`${BASE}/articles`, {
      topic: query.topic,
      source: query.source,
      q: query.q,
      page: query.page,
    }), {}, { signal })
  },
  article(id: number, signal?: AbortSignal) {
    return requestJson<NewsArticleDetail>(`${BASE}/articles/${encodeURIComponent(id)}`, {}, { signal })
  },
  /** Returns at once with the original when the translation is not ready yet. */
  articleWithoutTranslating(id: number, signal?: AbortSignal) {
    return requestJson<NewsArticleDetail>(`${BASE}/articles/${encodeURIComponent(id)}?translate=false`, {}, { signal })
  },
  latestRun(signal?: AbortSignal) {
    return requestJson<NewsRun | null>(`${BASE}/runs/latest`, {}, { signal })
  },
  refresh(signal?: AbortSignal) {
    return requestJson<{ accepted: boolean; run_id: number | null }>(`${BASE}/refresh`, jsonRequest('POST', {}), { signal })
  },
  sources(signal?: AbortSignal) {
    return requestJson<NewsSource[]>(`${BASE}/sources`, {}, { signal })
  },
  createSource(input: NewsSourceInput) {
    return requestJson<NewsSource>(`${BASE}/sources`, jsonRequest('POST', input))
  },
  updateSource(id: number, patch: NewsSourcePatch) {
    return requestJson<NewsSource>(`${BASE}/sources/${encodeURIComponent(id)}`, jsonRequest('PUT', patch))
  },
  deleteSource(id: number) {
    return requestJson<void>(`${BASE}/sources/${encodeURIComponent(id)}`, { method: 'DELETE' })
  },
  testSource(rss_url: string) {
    return requestJson<NewsFeedItem[]>(`${BASE}/sources/test`, jsonRequest('POST', { rss_url }))
  },
  topics(signal?: AbortSignal) {
    return requestJson<NewsTopic[]>(`${BASE}/topics`, {}, { signal })
  },
  createTopic(input: NewsTopicInput) {
    return requestJson<NewsTopic>(`${BASE}/topics`, jsonRequest('POST', input))
  },
  updateTopic(id: number, patch: NewsTopicPatch) {
    return requestJson<NewsTopic>(`${BASE}/topics/${encodeURIComponent(id)}`, jsonRequest('PUT', patch))
  },
  deleteTopic(id: number) {
    return requestJson<void>(`${BASE}/topics/${encodeURIComponent(id)}`, { method: 'DELETE' })
  },
  settings(signal?: AbortSignal) {
    return requestJson<NewsSettings>(`${BASE}/settings`, {}, { signal })
  },
  llmProviders(signal?: AbortSignal) {
    return requestJson<NewsLlmProvider[]>(`${BASE}/llm-providers`, {}, { signal })
  },
  updateSettings(patch: NewsSettingsPatch) {
    return requestJson<NewsSettings>(`${BASE}/settings`, jsonRequest('PUT', patch))
  },
}
