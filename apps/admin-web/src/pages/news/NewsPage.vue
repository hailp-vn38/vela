<script setup lang="ts">
import { Activity, ArrowRight, ArrowUpRight, ChartNoAxesCombined, ChevronLeft, ChevronRight, Cpu, Globe2, Hash, LayoutGrid, MapPin, Newspaper, RefreshCw, Search, Settings2 } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'

import { newsApi } from '@/api/news'
import type { NewsArticleSummary, NewsRun, NewsSource, NewsTopic } from '@/api/types/news'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'
import { detailStatusLabel } from './detail-status'

const { t, formatDateTime } = useI18n()
const route = useRoute()
const router = useRouter()
const articles = ref<NewsArticleSummary[]>([])
const sources = ref<NewsSource[]>([])
const topics = ref<NewsTopic[]>([])
const latestRun = ref<NewsRun | null>(null)
const topicFilter = computed(() => typeof route.query.topic === 'string' ? route.query.topic : '')
const appliedSource = computed(() => {
  const source = typeof route.query.source === 'string' ? Number(route.query.source) : 0
  return Number.isSafeInteger(source) && source > 0 ? source : undefined
})
const appliedSearch = computed(() => typeof route.query.q === 'string' ? route.query.q.trim() : '')
const currentPage = computed(() => {
  const page = typeof route.query.page === 'string' ? Number(route.query.page) : 1
  return Number.isSafeInteger(page) && page > 0 ? page : 1
})
const feedHeading = ref<HTMLHeadingElement | null>(null)
const sourceFilter = ref(String(appliedSource.value ?? ''))
const searchQuery = ref(appliedSearch.value)
watch(appliedSource, source => { sourceFilter.value = String(source ?? '') })
watch(appliedSearch, search => { searchQuery.value = search })
const total = ref(0)
const pageCount = ref(1)
const topicNames = computed(() => new Map(topics.value.map(topic => [topic.slug, topic.name])))
const topicAppearance = new Map([
  ['technology', { icon: Cpu, color: 'violet' }],
  ['finance', { icon: ChartNoAxesCombined, color: 'green' }],
  ['world_politics', { icon: Globe2, color: 'blue' }],
  ['vietnam', { icon: MapPin, color: 'orange' }],
])
const runStatusLabels = new Map<string, MessageKey>([
  ['running', 'news.runRunning'],
  ['done', 'news.runDone'],
  ['aborted', 'news.runAborted'],
])
const runStatusLabel = computed(() => {
  if (!latestRun.value) return ''
  const key = runStatusLabels.get(latestRun.value.status)
  return key ? t(key) : latestRun.value.status
})
const loading = ref(true)
const refreshing = ref(false)
const error = ref('')
const articleError = ref('')
let articlesController: AbortController | null = null
let pageController: AbortController | null = null
let refreshController: AbortController | null = null

async function loadArticles() {
  articlesController?.abort()
  const requestController = new AbortController()
  articlesController = requestController
  loading.value = true
  articleError.value = ''
  const requestedPage = currentPage.value
  try {
    const page = await newsApi.articles({
      topic: topicFilter.value || undefined,
      source: appliedSource.value,
      q: appliedSearch.value || undefined,
      page: requestedPage,
    }, requestController.signal)
    if (requestController.signal.aborted) return
    const lastPage = Math.max(1, Math.ceil(page.total / page.page_size))
    if (requestedPage > lastPage) {
      await router.replace({ query: { ...route.query, page: lastPage > 1 ? String(lastPage) : undefined } })
      return
    }
    articles.value = page.items
    total.value = page.total
    pageCount.value = lastPage
  } catch (cause) {
    if (!requestController.signal.aborted) articleError.value = String(cause)
  } finally {
    if (!requestController.signal.aborted) loading.value = false
  }
}

function selectTopic(slug: string) {
  if (topicFilter.value === slug) return
  void router.replace({ query: { ...route.query, topic: slug || undefined, page: undefined } })
}

function applyFilters() {
  const q = searchQuery.value.trim()
  if (sourceFilter.value === String(appliedSource.value ?? '') && q === appliedSearch.value) {
    void loadArticles()
    return
  }
  void router.replace({ query: { ...route.query, source: sourceFilter.value || undefined, q: q || undefined, page: undefined } })
}

async function changePage(page: number) {
  const failure = await router.push({ query: { ...route.query, page: page > 1 ? String(page) : undefined } })
  if (!failure) feedHeading.value?.focus({ preventScroll: true })
}

async function loadPage() {
  pageController?.abort()
  const requestController = new AbortController()
  pageController = requestController
  const signal = requestController.signal
  try {
    const [sourceList, topicList, run] = await Promise.all([
      newsApi.sources(signal),
      newsApi.topics(signal),
      newsApi.latestRun(signal),
    ])
    if (signal?.aborted) return
    sources.value = sourceList
    topics.value = topicList
    latestRun.value = run
  } catch (cause) {
    if (!signal?.aborted) error.value = String(cause)
  }
}

async function refreshNow() {
  if (refreshing.value) return
  refreshing.value = true
  error.value = ''
  const requestController = new AbortController()
  refreshController = requestController
  try {
    const previousRun = await newsApi.latestRun(requestController.signal)
    if (requestController.signal.aborted) return
    latestRun.value = previousRun
    const { run_id: acceptedRunId } = await newsApi.refresh(requestController.signal)
    let targetRunId = acceptedRunId
    const waitDeadline = Date.now() + 10 * 60 * 1_000
    while (!requestController.signal.aborted && Date.now() < waitDeadline) {
      const run = await newsApi.latestRun(requestController.signal)
      if (requestController.signal.aborted) return
      latestRun.value = run
      if (targetRunId === null && run && (!previousRun || run.id > previousRun.id)) {
        targetRunId = run.id
      }
      if (targetRunId !== null && run && run.id >= targetRunId && run.status !== 'running') {
        await loadArticles()
        return
      }
      await new Promise(resolve => setTimeout(resolve, 1_000))
    }
    if (!requestController.signal.aborted) error.value = t('news.refreshStillRunning')
  } catch (cause) {
    if (!requestController.signal.aborted) error.value = String(cause)
  } finally {
    if (refreshController === requestController) {
      refreshController = null
      refreshing.value = false
    }
  }
}

watch([topicFilter, appliedSource, appliedSearch, currentPage], () => void loadArticles(), { immediate: true })
onMounted(() => void loadPage())
onBeforeUnmount(() => {
  articlesController?.abort()
  pageController?.abort()
  refreshController?.abort()
})
</script>

<template>
  <div class="news-page" data-testid="news-page">
    <header class="news-masthead">
      <h1>{{ t('news.title') }}</h1>
      <div class="news-actions">
        <RouterLink to="/news/settings" data-testid="news-settings-link" class="news-action">
          <Settings2 :size="16" aria-hidden="true" />
          {{ t('news.settings') }}
        </RouterLink>
        <button type="button" data-testid="news-refresh-now" :disabled="refreshing" class="news-action news-action-primary" @click="refreshNow">
          <RefreshCw :size="16" :class="{ 'motion-safe:animate-spin': refreshing }" aria-hidden="true" />
          {{ refreshing ? t('news.refreshing') : t('news.refreshNow') }}
        </button>
      </div>
    </header>

    <div class="news-layout">
      <aside class="news-sidebar">
        <nav class="news-topics" aria-labelledby="news-topics-heading">
          <h2 id="news-topics-heading" class="news-side-heading">{{ t('news.topics') }}</h2>
          <ul class="news-topic-list">
            <li>
              <button type="button" class="news-topic-button" :aria-pressed="topicFilter === ''" @click="selectTopic('')">
                <span class="news-topic-icon"><LayoutGrid :size="17" aria-hidden="true" /></span>
                <span>{{ t('news.allTopics') }}</span>
              </button>
            </li>
            <li v-for="topic in topics" :key="topic.id">
              <button type="button" class="news-topic-button" :aria-pressed="topicFilter === topic.slug" @click="selectTopic(topic.slug)">
                <span class="news-topic-icon" :data-color="topicAppearance.get(topic.slug)?.color">
                  <component :is="topicAppearance.get(topic.slug)?.icon ?? Hash" :size="17" aria-hidden="true" />
                </span>
                <span>{{ topic.name }}</span>
              </button>
            </li>
          </ul>
        </nav>

        <section class="news-run" aria-labelledby="news-run-heading" data-testid="news-latest-run">
          <h2 id="news-run-heading" class="news-side-heading">
            <Activity :size="15" aria-hidden="true" />
            {{ t('news.latestRun') }}
          </h2>
          <template v-if="latestRun">
            <p class="news-run-status" :data-status="latestRun.status">{{ runStatusLabel }}</p>
            <time :datetime="new Date(latestRun.started_at * 1000).toISOString()">{{ formatDateTime(new Date(latestRun.started_at * 1000)) }}</time>
            <p>{{ t('news.articlesAdded', { count: latestRun.stats.articles_added }) }}</p>
            <p v-if="latestRun.stats.errors.length" class="text-destructive">{{ t('news.runErrors', { count: latestRun.stats.errors.length }) }}</p>
          </template>
          <p v-else>{{ t('news.noRun') }}</p>
        </section>
      </aside>

      <section class="news-feed" aria-labelledby="news-feed-heading" :aria-busy="loading">
        <div class="news-feed-heading">
          <h2 id="news-feed-heading" ref="feedHeading" tabindex="-1">{{ topicNames.get(topicFilter) ?? t('news.allTopics') }}</h2>
          <span v-if="!loading && !articleError">{{ t('news.articleCount', { count: total }) }}</span>
        </div>
        <form class="news-filters" data-testid="news-filter-form" @submit.prevent="applyFilters">
          <label class="news-search">
            <span class="sr-only">{{ t('news.search') }}</span>
            <Search :size="17" aria-hidden="true" />
            <input v-model="searchQuery" type="search" data-testid="news-filter-query" :placeholder="t('news.searchPlaceholder')" class="admin-input" />
          </label>
          <label class="news-source">
            <span class="sr-only">{{ t('news.source') }}</span>
            <select v-model="sourceFilter" data-testid="news-filter-source" class="admin-input">
              <option value="">{{ t('news.allSources') }}</option>
              <option v-for="source in sources" :key="source.id" :value="String(source.id)">{{ source.name }}</option>
            </select>
          </label>
          <button type="submit" class="news-apply">{{ t('news.applyFilters') }}</button>
        </form>

        <p v-if="error" role="alert" class="rounded-lg border border-destructive/40 bg-destructive/5 p-3 text-sm text-destructive">{{ error }}</p>
        <p v-if="loading" role="status" data-testid="news-list-loading" class="news-feed-message">{{ t('news.loadingArticles') }}</p>
        <p v-else-if="articleError" role="alert" class="rounded-lg border border-destructive/40 bg-destructive/5 p-3 text-sm text-destructive">{{ articleError }}</p>
        <p v-else-if="!articles.length" class="news-feed-message">{{ t('news.empty') }}</p>
        <ul v-else class="news-stories">
          <li v-for="(article, index) in articles" :key="article.id" :class="{ 'news-lead': index === 0 }">
            <RouterLink :to="{ name: 'news-article', params: { articleId: article.id }, query: route.query }" :data-testid="`news-article-${article.id}`" class="news-story">
              <div v-if="article.image_url || index === 0" class="news-story-media" :data-color="topicAppearance.get(article.topic_slug)?.color">
                <component :is="topicAppearance.get(article.topic_slug)?.icon ?? Newspaper" :size="index === 0 ? 76 : 24" aria-hidden="true" />
                <img v-if="article.image_url" :src="article.image_url" alt="" :loading="index === 0 ? 'eager' : 'lazy'" referrerpolicy="no-referrer" data-testid="news-article-cover" @error="($event.target as HTMLImageElement).hidden = true">
              </div>
              <div class="news-story-body">
                <div class="news-story-meta">
                  <span class="news-story-topic" :data-color="topicAppearance.get(article.topic_slug)?.color">{{ topicNames.get(article.topic_slug) ?? article.topic_slug }}</span>
                  <span>{{ article.source_name }}</span>
                </div>
                <h3>{{ article.title || article.original_title }}</h3>
                <p v-if="article.summary" class="news-summary">{{ article.summary }}</p>
                <div class="news-story-footer">
                  <time v-if="article.published_at" :datetime="article.published_at">{{ formatDateTime(article.published_at) }}</time>
                  <span v-if="article.title && article.original_title && article.title !== article.original_title" data-testid="news-translated-marker" class="news-translated">{{ t('news.translated') }}</span>
                  <span v-else data-testid="news-original-marker">{{ t('news.original') }}</span>
                  <span class="news-detail-status" :data-status="article.detail_status" :data-testid="`news-detail-status-${article.id}`">{{ detailStatusLabel(article, t) }}</span>
                </div>
              </div>
              <ArrowUpRight v-if="index === 0" class="news-story-arrow" :size="20" aria-hidden="true" />
              <ArrowRight v-else class="news-story-arrow" :size="16" aria-hidden="true" />
            </RouterLink>
          </li>
        </ul>
        <nav v-if="!articleError && pageCount > 1" class="news-pagination" :aria-label="t('news.pagination')">
          <div>
            <Button type="button" size="sm" variant="outline" :disabled="loading || currentPage <= 1" @click="changePage(currentPage - 1)">
              <ChevronLeft :size="16" aria-hidden="true" />
              {{ t('common.previous') }}
            </Button>
            <Button type="button" size="sm" variant="outline" :disabled="loading || currentPage >= pageCount" @click="changePage(currentPage + 1)">
              {{ t('common.next') }}
              <ChevronRight :size="16" aria-hidden="true" />
            </Button>
          </div>
          <span>{{ t('news.pagePosition', { page: currentPage, total: pageCount }) }}</span>
        </nav>
      </section>
    </div>
  </div>
</template>

<style scoped src="./news-page.css"></style>
