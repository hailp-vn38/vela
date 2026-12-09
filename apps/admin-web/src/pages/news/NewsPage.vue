<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { newsApi } from '@/api/news'
import type { NewsArticleSummary, NewsRun, NewsSource, NewsTopic } from '@/api/types/news'
import PageHeader from '@/components/admin/PageHeader.vue'
import { useI18n } from '@/composables/useI18n'

const { t, formatDateTime } = useI18n()
const articles = ref<NewsArticleSummary[]>([])
const sources = ref<NewsSource[]>([])
const topics = ref<NewsTopic[]>([])
const latestRun = ref<NewsRun | null>(null)
const topicFilter = ref('')
const sourceFilter = ref('')
const searchQuery = ref('')
const loading = ref(true)
const refreshing = ref(false)
const error = ref('')
let articlesController: AbortController | null = null
let pageController: AbortController | null = null
let refreshController: AbortController | null = null

async function loadArticles() {
  articlesController?.abort()
  const requestController = new AbortController()
  articlesController = requestController
  loading.value = true
  error.value = ''
  try {
    const page = await newsApi.articles({
      topic: topicFilter.value || undefined,
      source: sourceFilter.value ? Number(sourceFilter.value) : undefined,
      q: searchQuery.value.trim() || undefined,
      page: 1,
    }, requestController.signal)
    articles.value = page.items
  } catch (cause) {
    if (!requestController.signal.aborted) error.value = String(cause)
  } finally {
    if (!requestController.signal.aborted) loading.value = false
  }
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

onMounted(() => {
  void loadArticles()
  void loadPage()
})
onBeforeUnmount(() => {
  articlesController?.abort()
  pageController?.abort()
  refreshController?.abort()
})
</script>

<template>
  <main class="space-y-6" data-testid="news-page">
    <PageHeader :eyebrow="t('news.eyebrow')" :title="t('news.title')" :description="t('news.description')">
      <template #actions>
        <RouterLink to="/news/settings" data-testid="news-settings-link" class="inline-flex h-10 items-center rounded-md border border-border px-4 text-sm font-medium hover:bg-accent">
          {{ t('news.settings') }}
        </RouterLink>
        <button type="button" data-testid="news-refresh-now" :disabled="refreshing" class="inline-flex h-10 items-center rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground disabled:cursor-wait disabled:opacity-60" @click="refreshNow">
          {{ refreshing ? t('news.refreshing') : t('news.refreshNow') }}
        </button>
      </template>
    </PageHeader>

    <section class="rounded-xl border border-border bg-card p-4" aria-labelledby="news-run-heading" data-testid="news-latest-run">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h2 id="news-run-heading" class="font-semibold">{{ t('news.latestRun') }}</h2>
        <template v-if="latestRun">
          <span class="rounded-full bg-muted px-3 py-1 text-xs font-medium">{{ latestRun.status }}</span>
          <span class="text-sm text-muted-foreground">{{ t('news.articlesAdded', { count: latestRun.stats.articles_added }) }}</span>
          <time class="text-sm text-muted-foreground" :datetime="new Date(latestRun.started_at * 1000).toISOString()">{{ formatDateTime(new Date(latestRun.started_at * 1000)) }}</time>
        </template>
        <p v-else class="text-sm text-muted-foreground">{{ t('news.noRun') }}</p>
      </div>
      <p v-if="latestRun?.stats.errors.length" class="mt-2 text-sm text-destructive">
        {{ t('news.runErrors', { count: latestRun.stats.errors.length }) }}
      </p>
    </section>

    <form class="grid gap-3 rounded-xl border border-border bg-card p-4 sm:grid-cols-[1fr_1fr_2fr_auto] sm:items-end" data-testid="news-filter-form" @submit.prevent="loadArticles">
      <label class="grid gap-1.5 text-sm font-medium">
        {{ t('news.topic') }}
        <select v-model="topicFilter" data-testid="news-filter-topic" class="h-10 rounded-md border border-input bg-background px-3 font-normal">
          <option value="">{{ t('news.allTopics') }}</option>
          <option v-for="topic in topics" :key="topic.id" :value="topic.slug">{{ topic.name }}</option>
        </select>
      </label>
      <label class="grid gap-1.5 text-sm font-medium">
        {{ t('news.source') }}
        <select v-model="sourceFilter" data-testid="news-filter-source" class="h-10 rounded-md border border-input bg-background px-3 font-normal">
          <option value="">{{ t('news.allSources') }}</option>
          <option v-for="source in sources" :key="source.id" :value="String(source.id)">{{ source.name }}</option>
        </select>
      </label>
      <label class="grid gap-1.5 text-sm font-medium">
        {{ t('news.search') }}
        <input v-model="searchQuery" data-testid="news-filter-query" :placeholder="t('news.searchPlaceholder')" class="h-10 rounded-md border border-input bg-background px-3 font-normal" />
      </label>
      <button type="submit" class="h-10 rounded-md border border-border px-4 text-sm font-medium hover:bg-accent">{{ t('news.applyFilters') }}</button>
    </form>

    <p v-if="error" role="alert" class="rounded-lg border border-destructive/40 bg-destructive/5 p-3 text-sm text-destructive">{{ error }}</p>
    <p v-if="loading" role="status" data-testid="news-list-loading" class="py-8 text-center text-sm text-muted-foreground">{{ t('news.loadingArticles') }}</p>
    <p v-else-if="!articles.length" class="rounded-xl border border-dashed border-border p-8 text-center text-sm text-muted-foreground">{{ t('news.empty') }}</p>
    <ul v-else class="grid gap-3">
      <li v-for="article in articles" :key="article.id">
        <RouterLink :to="{ name: 'news-article', params: { articleId: article.id } }" :data-testid="`news-article-${article.id}`" class="flex gap-4 rounded-xl border border-border bg-card p-4 transition hover:border-primary/50 hover:bg-accent/30">
          <img v-if="article.image_url" :src="article.image_url" alt="" loading="lazy" referrerpolicy="no-referrer" data-testid="news-article-cover" class="h-20 w-28 shrink-0 rounded-lg bg-muted object-cover sm:h-24 sm:w-36" @error="($event.target as HTMLImageElement).style.display = 'none'">
          <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <h2 class="text-lg font-semibold leading-snug">{{ article.title || article.original_title }}</h2>
            <span v-if="article.title && article.original_title && article.title !== article.original_title" data-testid="news-translated-marker" class="rounded-full bg-primary/10 px-2.5 py-1 text-xs font-medium text-primary">{{ t('news.translated') }}</span>
            <span v-else data-testid="news-original-marker" class="rounded-full bg-muted px-2.5 py-1 text-xs font-medium text-muted-foreground">{{ t('news.original') }}</span>
          </div>
          <p v-if="article.summary" class="mt-2 line-clamp-2 text-sm leading-relaxed text-muted-foreground">{{ article.summary }}</p>
          <div class="mt-3 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
            <span>{{ article.source_name }}</span>
            <span>·</span>
            <span>{{ article.topic_slug }}</span>
            <time v-if="article.published_at" :datetime="article.published_at">{{ formatDateTime(article.published_at) }}</time>
          </div>
          </div>
        </RouterLink>
      </li>
    </ul>
  </main>
</template>
