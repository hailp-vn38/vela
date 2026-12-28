export type NewsDetailStatus = 'pending' | 'ready' | 'partial' | 'failed' | 'summary_only'

export interface NewsArticleSummary {
  id: number
  source_id: number
  source_name: string
  topic_slug: string
  url: string
  original_title: string
  title: string
  summary: string
  published_at: string | null
  discovered_at: number
  image_url: string | null
  detail_status: NewsDetailStatus
  /** Why the last fetch failed: blocked, timeout, empty, failed or http_<status>. */
  detail_error: string | null
}

export interface NewsArticleDetail extends NewsArticleSummary {
  markdown: string
  markdown_translated_lang: string | null
  /** The Markdown is the original; requesting the article again returns a translation. */
  translation_pending: boolean
  /** Summary written by the LLM in the target language, as Markdown. */
  ai_summary: string | null
}

export interface NewsArticlePage {
  items: NewsArticleSummary[]
  page: number
  page_size: number
  total: number
}

export type NewsTranslationMode = 'auto' | 'off'

export interface NewsSource {
  id: number
  name: string
  rss_url: string
  topic_id: number
  language: string
  enabled: boolean
  translate: NewsTranslationMode
  fetch_detail: boolean
  content_selector: string | null
  created_at: number
  details_ready: number
  details_attempted: number
}

export interface NewsSourceInput {
  name: string
  rss_url: string
  topic_id: number
  language: string
  enabled: boolean
  translate: NewsTranslationMode
  fetch_detail: boolean
  content_selector: string | null
}

export type NewsSourcePatch = Partial<NewsSourceInput>

export interface NewsTopic {
  id: number
  slug: string
  name: string
}

export interface NewsTopicInput {
  slug: string
  name: string
}

export type NewsTopicPatch = Partial<NewsTopicInput>

export interface NewsSettings {
  refresh_times: string[]
  timezone: string
  target_language: string
  llm_enabled: boolean
  /** Provider ref of a chat LLM (config or database); empty uses the server's default LLM. */
  llm_provider: string
  /** Days an article is kept: 1 to 7, or the default 90. */
  retention_days: number
}

export interface NewsLlmProvider {
  key: string
  name: string
  model: string
  is_default: boolean
}

export type NewsSettingsPatch = Partial<NewsSettings>

export interface NewsRunStats {
  sources_succeeded: number
  sources_failed: number
  articles_found: number
  articles_added: number
  titles_translated: number
  errors: string[]
}

export interface NewsRun {
  id: number
  trigger: string
  status: string
  started_at: number
  finished_at: number | null
  stats: NewsRunStats
}

export interface NewsFeedItem {
  url: string
  title: string
  summary: string
  published_at: string | null
}
