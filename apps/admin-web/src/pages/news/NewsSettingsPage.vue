<script setup lang="ts">
import { onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { newsApi } from '@/api/news'
import type { NewsLlmProvider, NewsSettings, NewsSource, NewsSourceInput, NewsTopic, NewsTopicInput } from '@/api/types/news'
import PageHeader from '@/components/admin/PageHeader.vue'
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()
const sources = ref<NewsSource[]>([])
const topics = ref<NewsTopic[]>([])
const settings = ref<NewsSettings>({ refresh_times: [], timezone: 'UTC', target_language: 'en', llm_enabled: false, llm_provider: '' })
const llmProviders = ref<NewsLlmProvider[]>([])
const refreshTimesText = ref('')
const loading = ref(true)
const savingSettings = ref(false)
const error = ref('')
const testingFeedKey = ref<string | null>(null)
const feedTestResults = ref<Record<string, { message: string; failed: boolean }>>({})
const sourceDraft = reactive<NewsSourceInput>({
  name: '',
  rss_url: '',
  topic_id: 0,
  language: 'en',
  enabled: true,
  translate: 'auto',
  fetch_detail: false,
  content_selector: null,
})
const topicDraft = reactive<NewsTopicInput>({ slug: '', name: '' })
let controller: AbortController | null = null

function optionalSelector(value: string | null) {
  return value?.trim() || null
}

async function load() {
  controller?.abort()
  controller = new AbortController()
  loading.value = true
  error.value = ''
  try {
    const [sourceList, topicList, currentSettings, providerList] = await Promise.all([
      newsApi.sources(controller.signal),
      newsApi.topics(controller.signal),
      newsApi.settings(controller.signal),
      newsApi.llmProviders(controller.signal),
    ])
    if (controller.signal.aborted) return
    sources.value = sourceList
    topics.value = topicList
    settings.value = currentSettings
    llmProviders.value = providerList
    refreshTimesText.value = currentSettings.refresh_times.join(', ')
    sourceDraft.topic_id = topicList[0]?.id ?? 0
  } catch (cause) {
    if (!controller.signal.aborted) error.value = String(cause)
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

async function saveSource(source: NewsSource) {
  error.value = ''
  try {
    const saved = await newsApi.updateSource(source.id, {
      name: source.name,
      rss_url: source.rss_url,
      topic_id: source.topic_id,
      language: source.language,
      enabled: source.enabled,
      translate: source.translate,
      fetch_detail: source.fetch_detail,
      content_selector: optionalSelector(source.content_selector),
    })
    const index = sources.value.findIndex(item => item.id === source.id)
    if (index >= 0) sources.value[index] = saved
  } catch (cause) {
    error.value = String(cause)
  }
}

async function createSource() {
  error.value = ''
  try {
    const created = await newsApi.createSource({
      ...sourceDraft,
      content_selector: optionalSelector(sourceDraft.content_selector),
    })
    sources.value.push(created)
    Object.assign(sourceDraft, {
      name: '', rss_url: '', language: 'en', enabled: true,
      translate: 'auto', fetch_detail: false, content_selector: null,
    })
  } catch (cause) {
    error.value = String(cause)
  }
}

async function deleteSource(id: number) {
  error.value = ''
  try {
    await newsApi.deleteSource(id)
    sources.value = sources.value.filter(source => source.id !== id)
  } catch (cause) {
    error.value = String(cause)
  }
}

async function testFeed(url: string, key: string) {
  if (!url.trim()) return
  testingFeedKey.value = key
  error.value = ''
  try {
    const items = await newsApi.testSource(url.trim())
    feedTestResults.value[key] = {
      message: items.length
        ? items.map(item => item.title).slice(0, 3).join(' · ')
        : t('news.feedNoItems'),
      failed: false,
    }
  } catch (cause) {
    feedTestResults.value[key] = { message: String(cause), failed: true }
  } finally {
    testingFeedKey.value = null
  }
}

async function saveTopic(topic: NewsTopic) {
  error.value = ''
  try {
    const saved = await newsApi.updateTopic(topic.id, { slug: topic.slug, name: topic.name })
    const index = topics.value.findIndex(item => item.id === topic.id)
    if (index >= 0) topics.value[index] = saved
  } catch (cause) {
    error.value = String(cause)
  }
}

async function createTopic() {
  error.value = ''
  try {
    const created = await newsApi.createTopic({ ...topicDraft })
    topics.value.push(created)
    sourceDraft.topic_id ||= created.id
    topicDraft.slug = ''
    topicDraft.name = ''
  } catch (cause) {
    error.value = String(cause)
  }
}

async function deleteTopic(id: number) {
  error.value = ''
  try {
    await newsApi.deleteTopic(id)
    topics.value = topics.value.filter(topic => topic.id !== id)
  } catch (cause) {
    error.value = String(cause)
  }
}

async function saveSettings() {
  savingSettings.value = true
  error.value = ''
  try {
    const saved = await newsApi.updateSettings({
      refresh_times: refreshTimesText.value.split(',').map(value => value.trim()).filter(Boolean),
      timezone: settings.value.timezone,
      target_language: settings.value.target_language,
      llm_enabled: settings.value.llm_enabled,
      llm_provider: settings.value.llm_provider,
    })
    settings.value = saved
    refreshTimesText.value = saved.refresh_times.join(', ')
  } catch (cause) {
    error.value = String(cause)
  } finally {
    savingSettings.value = false
  }
}

onMounted(() => void load())
onBeforeUnmount(() => controller?.abort())
</script>

<template>
  <main class="space-y-6" data-testid="news-settings-page">
    <PageHeader :eyebrow="t('news.eyebrow')" :title="t('news.settingsTitle')" :description="t('news.settingsDescription')">
      <template #actions>
        <RouterLink to="/news" class="inline-flex h-10 items-center rounded-md border border-border px-4 text-sm font-medium hover:bg-accent">{{ t('news.backToNews') }}</RouterLink>
      </template>
    </PageHeader>

    <p v-if="error" role="alert" class="rounded-lg border border-destructive/40 bg-destructive/5 p-3 text-sm text-destructive">{{ error }}</p>
    <p v-if="loading" role="status" data-testid="news-settings-loading" class="py-4 text-sm text-muted-foreground">{{ t('news.loadingSettings') }}</p>

    <template v-else>
      <section class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5" aria-labelledby="news-sources-heading">
        <div>
          <h2 id="news-sources-heading" class="text-lg font-semibold">{{ t('news.sources') }}</h2>
          <p class="mt-1 text-sm text-muted-foreground">{{ t('news.sourcesDescription') }}</p>
        </div>

        <article v-for="source in sources" :key="source.id" class="grid gap-3 rounded-lg border border-border/70 p-4 lg:grid-cols-4" :data-testid="`news-source-${source.id}`">
          <label class="grid gap-1 text-sm font-medium">{{ t('news.name') }}<input v-model="source.name" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.feedUrl') }}<input v-model="source.rss_url" type="url" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.topic') }}
            <select v-model.number="source.topic_id" class="h-9 rounded-md border border-input bg-background px-3 font-normal"><option v-for="topic in topics" :key="topic.id" :value="topic.id">{{ topic.name }}</option></select>
          </label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.language') }}<input v-model="source.language" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.translationMode') }}<select v-model="source.translate" :data-testid="`news-source-translate-${source.id}`" class="h-9 rounded-md border border-input bg-background px-3 font-normal"><option value="auto">{{ t('news.translateAuto') }}</option><option value="off">{{ t('news.translateOff') }}</option></select></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.contentSelector') }}<input v-model="source.content_selector" :data-testid="`news-source-content-selector-${source.id}`" :placeholder="t('news.contentSelectorHint')" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <div class="flex flex-wrap items-center gap-4 lg:col-span-2">
            <label class="inline-flex items-center gap-2 text-sm"><input v-model="source.enabled" type="checkbox" />{{ t('news.sourceEnabled') }}</label>
            <label class="inline-flex items-center gap-2 text-sm"><input v-model="source.fetch_detail" :data-testid="`news-source-fetch-detail-${source.id}`" type="checkbox" />{{ t('news.fetchArticleDetail') }}</label>
          </div>
          <div class="flex items-center gap-2 lg:col-span-4">
            <button type="button" :data-testid="`news-source-save-${source.id}`" class="h-9 rounded-md bg-primary px-3 text-sm font-medium text-primary-foreground" @click="saveSource(source)">{{ t('news.save') }}</button>
            <button type="button" :data-testid="`news-source-feed-test-${source.id}`" :disabled="testingFeedKey === String(source.id)" class="h-9 rounded-md border border-border px-3 text-sm disabled:opacity-60" @click="testFeed(source.rss_url, String(source.id))">{{ testingFeedKey === String(source.id) ? t('news.testingFeed') : t('news.testFeed') }}</button>
            <button type="button" :data-testid="`news-source-delete-${source.id}`" class="h-9 rounded-md border border-border px-3 text-sm" @click="deleteSource(source.id)">{{ t('news.delete') }}</button>
          </div>
          <p v-if="feedTestResults[String(source.id)]" :data-testid="`news-source-feed-result-${source.id}`" :role="feedTestResults[String(source.id)]?.failed ? 'alert' : 'status'" class="text-sm lg:col-span-4" :class="feedTestResults[String(source.id)]?.failed ? 'text-destructive' : 'text-muted-foreground'">{{ feedTestResults[String(source.id)]?.message }}</p>
        </article>

        <form class="grid gap-3 rounded-lg border border-dashed border-border p-4 lg:grid-cols-4" data-testid="news-source-create-form" @submit.prevent="createSource">
          <h3 class="text-sm font-semibold lg:col-span-4">{{ t('news.addSource') }}</h3>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.name') }}<input v-model="sourceDraft.name" data-testid="news-source-new-name" required class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.feedUrl') }}<input v-model="sourceDraft.rss_url" data-testid="news-source-new-url" type="url" required class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.topic') }}<select v-model.number="sourceDraft.topic_id" required class="h-9 rounded-md border border-input bg-background px-3 font-normal"><option v-for="topic in topics" :key="topic.id" :value="topic.id">{{ topic.name }}</option></select></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.language') }}<input v-model="sourceDraft.language" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.translationMode') }}<select v-model="sourceDraft.translate" class="h-9 rounded-md border border-input bg-background px-3 font-normal"><option value="auto">{{ t('news.translateAuto') }}</option><option value="off">{{ t('news.translateOff') }}</option></select></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.contentSelector') }}<input v-model="sourceDraft.content_selector" data-testid="news-source-new-content-selector" :placeholder="t('news.contentSelectorHint')" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <div class="flex flex-wrap items-center gap-4 lg:col-span-2">
            <label class="inline-flex items-center gap-2 text-sm"><input v-model="sourceDraft.enabled" type="checkbox" />{{ t('news.sourceEnabled') }}</label>
            <label class="inline-flex items-center gap-2 text-sm"><input v-model="sourceDraft.fetch_detail" data-testid="news-source-new-fetch-detail" type="checkbox" />{{ t('news.fetchArticleDetail') }}</label>
          </div>
          <div class="lg:col-span-4"><button type="submit" data-testid="news-source-create" class="h-9 rounded-md bg-primary px-3 text-sm font-medium text-primary-foreground">{{ t('news.createSource') }}</button></div>
          <div class="lg:col-span-4">
            <button type="button" data-testid="news-source-feed-test-new" :disabled="testingFeedKey === 'new'" class="h-9 rounded-md border border-border px-3 text-sm disabled:opacity-60" @click="testFeed(sourceDraft.rss_url, 'new')">{{ testingFeedKey === 'new' ? t('news.testingFeed') : t('news.testFeed') }}</button>
            <p v-if="feedTestResults.new" data-testid="news-source-feed-result-new" :role="feedTestResults.new.failed ? 'alert' : 'status'" class="mt-2 text-sm" :class="feedTestResults.new.failed ? 'text-destructive' : 'text-muted-foreground'">{{ feedTestResults.new.message }}</p>
          </div>
        </form>
      </section>

      <section class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5" aria-labelledby="news-topics-heading">
        <div>
          <h2 id="news-topics-heading" class="text-lg font-semibold">{{ t('news.topics') }}</h2>
          <p class="mt-1 text-sm text-muted-foreground">{{ t('news.topicsDescription') }}</p>
        </div>
        <div v-for="topic in topics" :key="topic.id" class="grid gap-3 rounded-lg border border-border/70 p-4 sm:grid-cols-[1fr_1fr_auto_auto] sm:items-end" :data-testid="`news-topic-${topic.id}`">
          <label class="grid gap-1 text-sm font-medium">{{ t('news.topicSlug') }}<input v-model="topic.slug" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.name') }}<input v-model="topic.name" :data-testid="`news-topic-name-${topic.id}`" class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <button type="button" :data-testid="`news-topic-save-${topic.id}`" class="h-9 rounded-md bg-primary px-3 text-sm font-medium text-primary-foreground" @click="saveTopic(topic)">{{ t('news.save') }}</button>
          <button type="button" :data-testid="`news-topic-delete-${topic.id}`" class="h-9 rounded-md border border-border px-3 text-sm" @click="deleteTopic(topic.id)">{{ t('news.delete') }}</button>
        </div>
        <form class="grid gap-3 rounded-lg border border-dashed border-border p-4 sm:grid-cols-[1fr_1fr_auto] sm:items-end" data-testid="news-topic-create-form" @submit.prevent="createTopic">
          <label class="grid gap-1 text-sm font-medium">{{ t('news.topicSlug') }}<input v-model="topicDraft.slug" data-testid="news-topic-new-slug" required class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1 text-sm font-medium">{{ t('news.name') }}<input v-model="topicDraft.name" data-testid="news-topic-new-name" required class="h-9 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <button type="submit" class="h-9 rounded-md bg-primary px-3 text-sm font-medium text-primary-foreground">{{ t('news.createTopic') }}</button>
        </form>
      </section>

      <section class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5" aria-labelledby="news-schedule-heading">
        <div>
          <h2 id="news-schedule-heading" class="text-lg font-semibold">{{ t('news.scheduleSettings') }}</h2>
          <p class="mt-1 text-sm text-muted-foreground">{{ t('news.scheduleDescription') }}</p>
        </div>
        <form class="grid gap-3 sm:grid-cols-2" data-testid="news-settings-form" @submit.prevent="saveSettings">
          <label class="grid gap-1.5 text-sm font-medium">{{ t('news.refreshTimes') }}<input v-model="refreshTimesText" data-testid="news-refresh-times" :placeholder="t('news.refreshTimesHint')" class="h-10 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1.5 text-sm font-medium">{{ t('news.timezone') }}<input v-model="settings.timezone" data-testid="news-timezone" class="h-10 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="grid gap-1.5 text-sm font-medium">{{ t('news.targetLanguage') }}<input v-model="settings.target_language" class="h-10 rounded-md border border-input bg-background px-3 font-normal" /></label>
          <label class="flex items-center gap-2 self-end pb-2 text-sm"><input v-model="settings.llm_enabled" data-testid="news-llm-enabled" type="checkbox" />{{ t('news.llmEnabled') }}</label>
          <label class="grid gap-1.5 text-sm font-medium sm:col-span-2">{{ t('news.llmProvider') }}
            <select v-model="settings.llm_provider" data-testid="news-llm-provider" class="h-10 rounded-md border border-input bg-background px-3 font-normal">
              <option value="">{{ t('news.llmProviderDefault') }}</option>
              <option v-for="provider in llmProviders" :key="provider.key" :value="provider.key">{{ provider.name }} · {{ provider.model }}{{ provider.is_default ? ` (${t('news.llmProviderIsDefault')})` : '' }}</option>
            </select>
          </label>
          <div class="sm:col-span-2"><button type="submit" data-testid="news-settings-save" :disabled="savingSettings" class="h-10 rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground disabled:opacity-60">{{ savingSettings ? t('news.saving') : t('news.saveSettings') }}</button></div>
        </form>
      </section>
    </template>
  </main>
</template>
