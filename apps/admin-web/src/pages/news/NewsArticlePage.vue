<script setup lang="ts">
import { ArrowLeft, ArrowRight, ArrowUpRight, Layers, Languages, Newspaper, Sparkles } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'

import { isApiError } from '@/api/errors'
import { newsApi } from '@/api/news'
import type { NewsArticleDetail, NewsArticleSummary, NewsTopic } from '@/api/types/news'
import { useI18n } from '@/composables/useI18n'
import { renderMarkdown } from '@/lib/markdown'
import { detailStatusLabel } from './detail-status'

const route = useRoute()
const { t, formatDateTime } = useI18n()
const article = ref<NewsArticleDetail | null>(null)
const loading = ref(true)
const error = ref('')
const coverFailed = ref(false)
const topics = ref<NewsTopic[]>([])
const related = ref<NewsArticleSummary[]>([])
const relatedLoading = ref(false)
const topicName = computed(() => topics.value.find(topic => topic.slug === article.value?.topic_slug)?.name)
const showRelated = computed(() => relatedLoading.value || related.value.length > 0)
const markdown = computed(() => renderMarkdown(article.value?.markdown ?? ''))
const aiSummary = computed(() => renderMarkdown(article.value?.ai_summary ?? ''))
const translation = ref<'idle' | 'running' | 'failed'>('idle')
const coverUrl = computed(() => {
  const image = article.value?.image_url
  return image && !coverFailed.value && !article.value?.markdown.includes(image) ? image : null
})
let controller: AbortController | null = null
const topicsController = new AbortController()

async function loadRelated(detail: NewsArticleDetail, signal: AbortSignal) {
  relatedLoading.value = true
  try {
    const page = await newsApi.articles({ topic: detail.topic_slug, page: 1 }, signal)
    if (!signal.aborted) related.value = page.items.filter(item => item.id !== detail.id).slice(0, 4)
  } catch {
    // The article can still be read when the list is unavailable.
  } finally {
    if (!signal.aborted) relatedLoading.value = false
  }
}

async function loadTranslation(id: number, signal: AbortSignal) {
  translation.value = 'running'
  try {
    const translated = await newsApi.article(id, signal)
    if (signal.aborted) return
    article.value = translated
    translation.value = translated.markdown_translated_lang ? 'idle' : 'failed'
  } catch {
    // The original stays readable.
    if (!signal.aborted) translation.value = 'failed'
  }
}

async function load() {
  const id = Number(route.params.articleId)
  controller?.abort()
  const requestController = new AbortController()
  controller = requestController
  article.value = null
  related.value = []
  relatedLoading.value = false
  coverFailed.value = false
  loading.value = true
  translation.value = 'idle'
  error.value = ''
  if (!Number.isSafeInteger(id) || id < 1) {
    error.value = t('news.articleNotFound')
    loading.value = false
    return
  }
  try {
    const detail = await newsApi.articleWithoutTranslating(id, requestController.signal)
    if (requestController.signal.aborted) return
    article.value = detail
    if (detail.topic_slug) void loadRelated(detail, requestController.signal)
    if (detail.translation_pending) void loadTranslation(id, requestController.signal)
  } catch (cause) {
    if (!requestController.signal.aborted) {
      error.value = isApiError(cause) && cause.status === 404 ? t('news.articleNotFound') : String(cause)
    }
  } finally {
    if (!requestController.signal.aborted) loading.value = false
  }
}

watch(() => route.params.articleId, () => void load(), { immediate: true })
onMounted(async () => {
  try {
    const list = await newsApi.topics(topicsController.signal)
    if (!topicsController.signal.aborted) topics.value = list
  } catch {
    // The topic link and recommendations work without the display name.
  }
})
onBeforeUnmount(() => {
  controller?.abort()
  topicsController.abort()
})
</script>

<template>
  <div class="news-reader" data-testid="news-article-page">
    <div class="news-reader-layout" :class="{ 'news-reader-has-related': showRelated }">
      <nav class="news-reader-nav" :aria-label="t('news.title')">
        <RouterLink :to="{ name: 'news', query: route.query }" class="news-reader-link" data-testid="news-back-link">
          <ArrowLeft :size="17" aria-hidden="true" />
          {{ t('news.backToNews') }}
        </RouterLink>
        <div v-if="article" class="news-reader-actions">
          <RouterLink v-if="article.topic_slug" :to="{ name: 'news', query: { topic: article.topic_slug } }" class="news-reader-link news-reader-topic">
            <Layers :size="17" aria-hidden="true" />
            {{ topicName ?? t('news.browseTopic') }}
          </RouterLink>
          <a :href="article.url" target="_blank" rel="noopener noreferrer" class="news-reader-link news-reader-source-link" data-testid="news-original-link">
            {{ t('news.openOriginal') }}
            <ArrowUpRight :size="16" aria-hidden="true" />
          </a>
        </div>
      </nav>

      <p v-if="loading" role="status" data-testid="news-article-loading" class="news-reader-state">
        {{ t('news.loadingArticle') }}
      </p>
      <p v-else-if="error" role="alert" class="news-reader-state text-destructive">{{ error }}</p>

      <article v-else-if="article" class="news-reader-article">
        <header class="news-reader-header">
          <div class="news-reader-meta">
            <span class="news-reader-publication"><Newspaper :size="17" aria-hidden="true" />{{ article.source_name }}</span>
            <time v-if="article.published_at" :datetime="article.published_at">{{ formatDateTime(article.published_at) }}</time>
            <span v-if="article.detail_status !== 'ready'" data-testid="news-article-status">{{ detailStatusLabel(article, t) }}</span>
          </div>
          <h1>{{ article.title || article.original_title }}</h1>
          <p v-if="article.summary" class="news-reader-summary">{{ article.summary }}</p>
        </header>

        <img v-if="coverUrl" :src="coverUrl" alt="" referrerpolicy="no-referrer" data-testid="news-article-cover" class="news-reader-cover" @error="coverFailed = true">

        <div class="news-reader-body">
          <section v-if="article.ai_summary" class="news-reader-ai" aria-labelledby="news-ai-summary" data-testid="news-ai-summary">
            <h2 id="news-ai-summary"><Sparkles :size="16" aria-hidden="true" />{{ t('news.aiSummary') }}</h2>
            <div class="news-markdown" v-html="aiSummary" />
          </section>
          <p v-if="translation !== 'idle'" role="status" class="news-reader-translation" data-testid="news-translation-status">
            <Languages :size="16" aria-hidden="true" />
            {{ t(translation === 'running' ? 'news.translating' : 'news.translationFailed') }}
          </p>
          <p v-if="article.markdown_translated_lang" class="news-reader-translation" data-testid="news-article-translation">
            <Languages :size="16" aria-hidden="true" />
            {{ t('news.translatedTo', { language: article.markdown_translated_lang }) }}
          </p>
          <div v-if="article.markdown.trim()" data-testid="news-article-markdown" class="news-markdown" v-html="markdown" />
          <p v-else class="text-muted-foreground">{{ t('news.articleBodyUnavailable') }}</p>
          <footer v-if="article.title && article.original_title && article.title !== article.original_title" class="news-reader-original">
            <span>{{ t('news.originalTitle') }}</span>
            <p>{{ article.original_title }}</p>
          </footer>
        </div>
      </article>

      <aside v-if="showRelated" class="news-related" aria-labelledby="news-related-heading">
        <h2 id="news-related-heading">{{ t('news.relatedArticles') }}</h2>
        <p v-if="relatedLoading" role="status" class="news-related-loading">{{ t('news.loadingArticles') }}</p>
        <ul v-else>
          <li v-for="item in related" :key="item.id">
            <RouterLink :to="{ name: 'news-article', params: { articleId: item.id }, query: route.query }" class="news-related-link">
              <div>
                <p class="news-related-source">{{ item.source_name }}</p>
                <h3>{{ item.title || item.original_title }}</h3>
              </div>
              <ArrowRight :size="16" aria-hidden="true" />
            </RouterLink>
          </li>
        </ul>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.news-reader {
  container: news-reader / inline-size;
}

.news-reader-layout {
  display: grid;
  align-items: start;
  gap: 1rem;
  width: min(100%, 86rem);
  margin-inline: auto;
}

.news-reader-nav {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.news-reader-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 0.5rem;
}

.news-reader-link {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  min-height: 2.5rem;
  padding-inline: 0.75rem;
  border: 1px solid var(--border);
  border-radius: 0.5rem;
  background: var(--card);
  font-size: 0.8125rem;
  font-weight: 650;
}

.news-reader-link svg {
  flex: none;
}

.news-reader-topic {
  overflow-wrap: anywhere;
}

.news-reader-link:hover {
  background: var(--muted);
}

.news-reader-link:focus-visible,
.news-related-link:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 2px;
}

.news-reader-source-link {
  border-color: transparent;
  background: #1e3e38;
  color: #e4f3ed;
}

.news-reader-source-link:hover {
  background: #315e54;
}

.news-reader-article,
.news-reader-state,
.news-related {
  min-width: 0;
  border: 1px solid var(--border);
  border-radius: 0.875rem;
  background: var(--card);
  overflow-wrap: anywhere;
}

.news-reader-state {
  padding: 2rem 1rem;
  text-align: center;
  font-size: 0.875rem;
}

.news-reader-state[role='status'] {
  color: var(--muted-foreground);
}

.news-reader-header {
  padding: clamp(1.25rem, 3vw, 2.25rem);
  border-radius: inherit;
  border-bottom-left-radius: 0;
  border-bottom-right-radius: 0;
  background: radial-gradient(ellipse at 96% 100%, #2f6660, transparent 72%), #172b2b;
  color: #f4faf7;
}

.news-reader-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.375rem 1rem;
  color: #d1e5dc;
  font-size: 0.8125rem;
}

.news-reader-publication {
  display: inline-flex;
  align-items: center;
  gap: 0.4375rem;
  font-weight: 700;
}

.news-reader-publication svg,
.news-reader-translation svg {
  flex: none;
}

.news-reader-header h1 {
  margin-top: 0.625rem;
  font-family: Georgia, 'Times New Roman', serif;
  font-size: clamp(1.875rem, 4vw, 3rem);
  letter-spacing: -0.025em;
  line-height: 1.09;
  text-wrap: pretty;
}

.news-reader-summary {
  max-width: 65ch;
  margin-top: 0.75rem;
  color: #d1e5dc;
  font-size: clamp(0.9375rem, 2vw, 1.0625rem);
  line-height: 1.62;
}

.news-reader-cover {
  display: block;
  width: 100%;
  max-height: 29rem;
  background: var(--muted);
  object-fit: contain;
}

.news-reader-body {
  width: min(100%, 48rem);
  margin-inline: auto;
  padding: clamp(1.25rem, 4vw, 2.75rem);
}

.news-reader-translation {
  display: flex;
  align-items: center;
  gap: 0.4375rem;
  margin-bottom: 1rem;
  color: var(--muted-foreground);
  font-size: 0.8125rem;
}

.news-reader-ai {
  margin-bottom: 1.5rem;
  padding: 1rem 1.125rem;
  border: 1px solid var(--border);
  border-radius: 0.75rem;
  background: var(--muted);
}

.news-reader-ai h2 {
  display: flex;
  align-items: center;
  gap: 0.4375rem;
  margin-bottom: 0.625rem;
  font-size: 0.875rem;
  font-weight: 700;
}

.news-reader-original {
  display: grid;
  gap: 0.25rem;
  margin-top: 1.5rem;
  padding-top: 1rem;
  border-top: 1px solid var(--border);
  font-size: 0.875rem;
}

.news-reader-original span {
  color: var(--muted-foreground);
  font-size: 0.75rem;
}

.news-related {
  padding: 0.875rem 1rem;
  border-top: 3px solid #408375;
}

.news-related h2 {
  font: 1.375rem/1.15 Georgia, 'Times New Roman', serif;
  letter-spacing: -0.02em;
}

.news-related ul {
  margin-top: 0.375rem;
}

.news-related li + li {
  border-top: 1px solid var(--border);
}

.news-related-link {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 0.625rem;
  padding: 0.75rem 0;
}

.news-related-link:hover h3 {
  text-decoration: underline;
  text-underline-offset: 0.2em;
}

.news-related-link svg,
.news-related-source,
.news-related-loading {
  color: var(--muted-foreground);
}

.news-related-source,
.news-related-loading {
  font-size: 0.75rem;
}

.news-related-loading {
  margin-top: 0.75rem;
}

.news-related-link h3 {
  margin-top: 0.25rem;
  font-size: 0.875rem;
  font-weight: 650;
  line-height: 1.35;
}

@container news-reader (min-width: 48rem) {
  .news-reader-has-related {
    grid-template-columns: minmax(0, 1fr) minmax(13.25rem, 25%);
  }

  .news-reader-nav {
    grid-column: 1 / -1;
  }

  .news-related {
    position: sticky;
    top: 1rem;
  }
}

@media (max-width: 63.999rem) {
  .news-related {
    top: 4.5rem;
  }
}

@container news-reader (min-width: 63rem) {
  .news-reader-layout {
    grid-template-columns: minmax(9rem, 14%) minmax(0, 1fr);
  }

  .news-reader-has-related {
    grid-template-columns: minmax(9rem, 14%) minmax(0, 1fr) minmax(14rem, 24%);
  }

  .news-reader-nav,
  .news-reader-actions {
    display: grid;
  }

  .news-reader-nav {
    position: sticky;
    top: 1rem;
    grid-column: auto;
    justify-content: stretch;
  }

  .news-reader-actions {
    margin-top: 0.375rem;
    padding-top: 0.875rem;
    border-top: 1px solid var(--border);
  }
}

.news-markdown {
  font-size: clamp(1rem, 2vw, 1.0625rem);
  line-height: 1.75;
}

.news-markdown :deep(> :first-child) { margin-top: 0; }
.news-markdown :deep(> :last-child) { margin-bottom: 0; }
.news-markdown :deep(h1), .news-markdown :deep(h2), .news-markdown :deep(h3) { margin: 1.4em 0 0.55em; font-weight: 650; line-height: 1.3; }
.news-markdown :deep(h1) { font-size: 1.7rem; }
.news-markdown :deep(h2) { font-size: 1.35rem; }
.news-markdown :deep(p), .news-markdown :deep(ul), .news-markdown :deep(ol), .news-markdown :deep(blockquote) { margin: 0.85em 0; }
.news-markdown :deep(ul), .news-markdown :deep(ol) { padding-left: 1.4em; }
.news-markdown :deep(ul) { list-style: disc; }
.news-markdown :deep(ol) { list-style: decimal; }
.news-markdown :deep(a) { color: var(--primary); text-decoration: underline; text-underline-offset: 3px; }
.news-markdown :deep(pre) { overflow-x: auto; border-radius: 0.5rem; background: var(--muted); padding: 1rem; }
.news-markdown :deep(img), .news-markdown :deep(video) { display: block; max-width: 100%; height: auto; margin: 1.25em auto 0.4em; border-radius: 0.75rem; }
.news-markdown :deep(img + em), .news-markdown :deep(p > em:only-child) { display: block; text-align: center; font-size: 0.875rem; color: var(--muted-foreground); }
.news-markdown :deep(blockquote) { border-left: 3px solid var(--border); padding-left: 1em; color: var(--muted-foreground); font-style: italic; }
.news-markdown :deep(hr) { margin: 2em 0; border-color: var(--border); }
.news-markdown :deep(.markdown-table-wrap) { overflow-x: auto; margin: 1em 0; }
.news-markdown :deep(table) { width: 100%; border-collapse: collapse; font-size: 0.9rem; }
.news-markdown :deep(th), .news-markdown :deep(td) { border: 1px solid var(--border); padding: 0.45em 0.75em; text-align: left; }
.news-markdown :deep(th) { background: var(--muted); font-weight: 600; }
</style>
