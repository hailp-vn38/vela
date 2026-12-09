<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import { RouterLink, useRoute } from 'vue-router'

import { newsApi } from '@/api/news'
import type { NewsArticleDetail } from '@/api/types/news'
import PageHeader from '@/components/admin/PageHeader.vue'
import { useI18n } from '@/composables/useI18n'
import { renderMarkdown } from '@/lib/markdown'

const route = useRoute()
const { t, formatDateTime } = useI18n()
const article = ref<NewsArticleDetail | null>(null)
const loading = ref(true)
const error = ref('')
let controller: AbortController | null = null

async function load() {
  const id = Number(route.params.articleId)
  controller?.abort()
  controller = new AbortController()
  article.value = null
  loading.value = true
  error.value = ''
  if (!Number.isSafeInteger(id) || id < 1) {
    error.value = t('news.articleNotFound')
    loading.value = false
    return
  }
  try {
    article.value = await newsApi.article(id, controller.signal)
  } catch (cause) {
    if (!controller.signal.aborted) error.value = String(cause)
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

watch(() => route.params.articleId, () => void load(), { immediate: true })
onBeforeUnmount(() => controller?.abort())
</script>

<template>
  <main class="space-y-6" data-testid="news-article-page">
    <p v-if="loading" role="status" data-testid="news-article-loading" class="rounded-xl border border-border bg-card p-8 text-center text-sm text-muted-foreground">{{ t('news.loadingArticle') }}</p>
    <p v-else-if="error" role="alert" class="rounded-lg border border-destructive/40 bg-destructive/5 p-4 text-sm text-destructive">{{ error }}</p>
    <template v-else-if="article">
      <PageHeader :eyebrow="article.source_name" :title="article.title || article.original_title" :description="article.summary">
        <template #actions>
          <RouterLink to="/news" class="inline-flex h-10 items-center rounded-md border border-border px-4 text-sm font-medium hover:bg-accent">{{ t('news.backToNews') }}</RouterLink>
          <a :href="article.url" target="_blank" rel="noopener noreferrer" data-testid="news-original-link" class="inline-flex h-10 items-center rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground">{{ t('news.openOriginal') }}</a>
        </template>
      </PageHeader>
      <div class="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
        <span>{{ article.topic_slug }}</span>
        <time v-if="article.published_at" :datetime="article.published_at">{{ formatDateTime(article.published_at) }}</time>
        <span v-if="article.markdown_translated_lang" data-testid="news-article-translation">{{ t('news.translatedTo', { language: article.markdown_translated_lang }) }}</span>
      </div>
      <img v-if="article.image_url && !article.markdown.includes(article.image_url)" :src="article.image_url" alt="" referrerpolicy="no-referrer" data-testid="news-article-cover" class="max-h-[28rem] w-full rounded-xl bg-muted object-cover">
      <article data-testid="news-article-markdown" class="news-markdown rounded-xl border border-border bg-card p-5 leading-7 sm:p-8" v-html="renderMarkdown(article.markdown)" />
      <p class="text-sm text-muted-foreground">{{ t('news.originalTitle') }}: {{ article.original_title }}</p>
    </template>
  </main>
</template>

<style scoped>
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
