<script setup lang="ts">
import { ArrowDownRight, ArrowLeft, ChevronDown, Clock3, Languages, Plus, Radio, Rss, Tags, Trash2, X } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { newsApi } from '@/api/news'
import type { NewsLlmProvider, NewsSettings, NewsSource, NewsSourceInput, NewsTopic, NewsTopicInput } from '@/api/types/news'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()
const sources = ref<NewsSource[]>([])
const topics = ref<NewsTopic[]>([])
const activeSourceCount = computed(() => sources.value.filter(source => source.enabled).length)
const topicNames = computed(() => new Map(topics.value.map(topic => [topic.id, topic.name])))
const settings = ref<NewsSettings>({ refresh_times: [], timezone: 'UTC', target_language: 'en', llm_enabled: false, llm_provider: '', retention_days: 90 })
const llmProviders = ref<NewsLlmProvider[]>([])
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
      refresh_times: [...new Set(settings.value.refresh_times)].filter(Boolean).sort(),
      timezone: settings.value.timezone,
      target_language: settings.value.target_language,
      llm_enabled: settings.value.llm_enabled,
      llm_provider: settings.value.llm_provider,
      retention_days: settings.value.retention_days,
    })
    settings.value = saved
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
  <main class="news-settings" data-testid="news-settings-page">
    <header class="news-settings-masthead">
      <div class="news-settings-intro">
        <RouterLink to="/news" class="news-settings-back">
          <ArrowLeft :size="15" aria-hidden="true" />
          {{ t('news.backToNews') }}
        </RouterLink>
        <h1>{{ t('news.settingsTitle') }}</h1>
        <p>{{ t('news.settingsDescription') }}</p>
      </div>
      <nav v-if="!loading" class="news-settings-index" :aria-label="t('news.settingsTitle')">
        <a href="#news-settings-sources">
          <Rss :size="16" aria-hidden="true" />
          <span>{{ t('news.sources') }}</span>
          <strong>{{ activeSourceCount }}/{{ sources.length }}</strong>
          <ArrowDownRight :size="14" aria-hidden="true" />
        </a>
        <a href="#news-settings-topics">
          <Tags :size="16" aria-hidden="true" />
          <span>{{ t('news.topics') }}</span>
          <strong>{{ topics.length }}</strong>
          <ArrowDownRight :size="14" aria-hidden="true" />
        </a>
        <a href="#news-settings-schedule">
          <Clock3 :size="16" aria-hidden="true" />
          <span>{{ t('news.scheduleSettings') }}</span>
          <strong>{{ settings.refresh_times.length }}</strong>
          <ArrowDownRight :size="14" aria-hidden="true" />
        </a>
      </nav>
    </header>

    <p v-if="error" role="alert" class="news-settings-message text-destructive">{{ error }}</p>
    <p v-if="loading" role="status" data-testid="news-settings-loading" class="news-settings-message">{{ t('news.loadingSettings') }}</p>

    <div v-else class="news-settings-layout">
      <div class="news-settings-library">
        <section id="news-settings-sources" class="news-settings-panel" aria-labelledby="news-sources-heading">
          <header class="news-panel-heading">
            <span class="news-panel-icon"><Radio :size="19" aria-hidden="true" /></span>
            <div>
              <h2 id="news-sources-heading">{{ t('news.sources') }}</h2>
              <p>{{ t('news.sourcesDescription') }}</p>
            </div>
          </header>
          <div class="news-source-list">
            <details class="news-source-entry news-source-create">
              <summary>
                <Plus :size="17" aria-hidden="true" />
                <span>{{ t('news.addSource') }}</span>
                <ChevronDown class="news-source-chevron" :size="16" aria-hidden="true" />
              </summary>
              <form class="news-source-form" data-testid="news-source-create-form" @submit.prevent="createSource">
                <label class="news-label">{{ t('news.name') }}<input v-model="sourceDraft.name" data-testid="news-source-new-name" required class="news-field" /></label>
                <label class="news-label">{{ t('news.feedUrl') }}<input v-model="sourceDraft.rss_url" data-testid="news-source-new-url" type="url" required class="news-field" /></label>
                <label class="news-label">{{ t('news.topic') }}<select v-model.number="sourceDraft.topic_id" required class="news-field"><option v-for="topic in topics" :key="topic.id" :value="topic.id">{{ topic.name }}</option></select></label>
                <label class="news-label">{{ t('news.language') }}<input v-model="sourceDraft.language" class="news-field" /></label>
                <label class="news-label">{{ t('news.translationMode') }}<select v-model="sourceDraft.translate" class="news-field"><option value="auto">{{ t('news.translateAuto') }}</option><option value="off">{{ t('news.translateOff') }}</option></select></label>
                <label class="news-label">{{ t('news.contentSelector') }}<input v-model="sourceDraft.content_selector" data-testid="news-source-new-content-selector" :placeholder="t('news.contentSelectorHint')" class="news-field" /></label>
                <div class="news-options">
                  <label class="news-check"><input v-model="sourceDraft.enabled" type="checkbox" />{{ t('news.sourceEnabled') }}</label>
                  <label class="news-check"><input v-model="sourceDraft.fetch_detail" data-testid="news-source-new-fetch-detail" type="checkbox" />{{ t('news.fetchArticleDetail') }}</label>
                </div>
                <div class="news-form-actions">
                  <Button type="submit" data-testid="news-source-create">{{ t('news.createSource') }}</Button>
                  <Button type="button" data-testid="news-source-feed-test-new" :disabled="testingFeedKey === 'new'" variant="outline" @click="testFeed(sourceDraft.rss_url, 'new')">{{ testingFeedKey === 'new' ? t('news.testingFeed') : t('news.testFeed') }}</Button>
                </div>
                <p v-if="feedTestResults.new" data-testid="news-source-feed-result-new" :role="feedTestResults.new.failed ? 'alert' : 'status'" class="news-feed-result" :class="feedTestResults.new.failed ? 'text-destructive' : 'text-muted-foreground'">{{ feedTestResults.new.message }}</p>
              </form>
            </details>

            <details v-for="source in sources" :key="source.id" class="news-source-entry" :data-testid="`news-source-${source.id}`">
              <summary>
                <span class="news-source-icon"><Rss :size="16" aria-hidden="true" /></span>
                <span class="news-source-info">
                  <strong>{{ source.name || t('news.source') }}</strong>
                  <span>{{ source.rss_url }}</span>
                </span>
                <span v-if="topicNames.has(source.topic_id)" class="news-source-topic">{{ topicNames.get(source.topic_id) }}</span>
                <span v-if="source.fetch_detail && source.details_attempted" class="news-source-rate" :data-testid="`news-source-rate-${source.id}`">{{ t('news.detailRate', { ready: source.details_ready, total: source.details_attempted }) }}</span>
                <span class="news-source-state" :data-enabled="source.enabled">
                  {{ t(source.enabled ? 'news.sourceEnabled' : 'news.sourceDisabled') }}
                </span>
                <ChevronDown class="news-source-chevron" :size="16" aria-hidden="true" />
              </summary>
              <div class="news-source-form">
                <label class="news-label">{{ t('news.name') }}<input v-model="source.name" class="news-field" /></label>
                <label class="news-label">{{ t('news.feedUrl') }}<input v-model="source.rss_url" type="url" class="news-field" /></label>
                <label class="news-label">{{ t('news.topic') }}
                  <select v-model.number="source.topic_id" class="news-field"><option v-for="topic in topics" :key="topic.id" :value="topic.id">{{ topic.name }}</option></select>
                </label>
                <label class="news-label">{{ t('news.language') }}<input v-model="source.language" class="news-field" /></label>
                <label class="news-label">{{ t('news.translationMode') }}<select v-model="source.translate" :data-testid="`news-source-translate-${source.id}`" class="news-field"><option value="auto">{{ t('news.translateAuto') }}</option><option value="off">{{ t('news.translateOff') }}</option></select></label>
                <label class="news-label">{{ t('news.contentSelector') }}<input v-model="source.content_selector" :data-testid="`news-source-content-selector-${source.id}`" :placeholder="t('news.contentSelectorHint')" class="news-field" /></label>
                <div class="news-options">
                  <label class="news-check"><input v-model="source.enabled" type="checkbox" />{{ t('news.sourceEnabled') }}</label>
                  <label class="news-check"><input v-model="source.fetch_detail" :data-testid="`news-source-fetch-detail-${source.id}`" type="checkbox" />{{ t('news.fetchArticleDetail') }}</label>
                </div>
                <div class="news-form-actions">
                  <Button type="button" :data-testid="`news-source-save-${source.id}`" @click="saveSource(source)">{{ t('news.save') }}</Button>
                  <Button type="button" :data-testid="`news-source-feed-test-${source.id}`" :disabled="testingFeedKey === String(source.id)" variant="outline" @click="testFeed(source.rss_url, String(source.id))">{{ testingFeedKey === String(source.id) ? t('news.testingFeed') : t('news.testFeed') }}</Button>
                  <Button type="button" :data-testid="`news-source-delete-${source.id}`" variant="ghost" class="text-destructive hover:text-destructive" @click="deleteSource(source.id)">{{ t('news.delete') }}</Button>
                </div>
                <p v-if="feedTestResults[String(source.id)]" :data-testid="`news-source-feed-result-${source.id}`" :role="feedTestResults[String(source.id)]?.failed ? 'alert' : 'status'" class="news-feed-result" :class="feedTestResults[String(source.id)]?.failed ? 'text-destructive' : 'text-muted-foreground'">{{ feedTestResults[String(source.id)]?.message }}</p>
              </div>
            </details>
          </div>
        </section>

        <section id="news-settings-topics" class="news-settings-panel" aria-labelledby="news-topics-heading">
          <header class="news-panel-heading">
            <span class="news-panel-icon news-panel-icon-topic"><Tags :size="19" aria-hidden="true" /></span>
            <div>
              <h2 id="news-topics-heading">{{ t('news.topics') }}</h2>
              <p>{{ t('news.topicsDescription') }}</p>
            </div>
          </header>
          <div class="news-topic-list">
            <div v-for="topic in topics" :key="topic.id" class="news-topic-row" :data-testid="`news-topic-${topic.id}`">
              <label class="news-label">{{ t('news.topicSlug') }}<input v-model="topic.slug" class="news-field" /></label>
              <label class="news-label">{{ t('news.name') }}<input v-model="topic.name" :data-testid="`news-topic-name-${topic.id}`" class="news-field" /></label>
              <div class="news-topic-actions">
                <Button type="button" variant="outline" :data-testid="`news-topic-save-${topic.id}`" @click="saveTopic(topic)">{{ t('news.save') }}</Button>
                <Button type="button" :data-testid="`news-topic-delete-${topic.id}`" variant="ghost" class="text-destructive hover:text-destructive" @click="deleteTopic(topic.id)">{{ t('news.delete') }}</Button>
              </div>
            </div>
            <form class="news-topic-row news-topic-create" data-testid="news-topic-create-form" @submit.prevent="createTopic">
              <label class="news-label">{{ t('news.topicSlug') }}<input v-model="topicDraft.slug" data-testid="news-topic-new-slug" required class="news-field" /></label>
              <label class="news-label">{{ t('news.name') }}<input v-model="topicDraft.name" data-testid="news-topic-new-name" required class="news-field" /></label>
              <Button type="submit">{{ t('news.createTopic') }}</Button>
            </form>
          </div>
        </section>
      </div>

      <section id="news-settings-schedule" class="news-settings-panel news-policy-panel" aria-labelledby="news-schedule-heading">
        <header class="news-panel-heading">
          <span class="news-panel-icon news-panel-icon-clock"><Clock3 :size="19" aria-hidden="true" /></span>
          <h2 id="news-schedule-heading">{{ t('news.scheduleSettings') }}</h2>
        </header>
        <form data-testid="news-settings-form" @submit.prevent="saveSettings">
          <div class="news-policy-fields">
            <p id="news-settings-schedule-hint">{{ t('news.scheduleDescription') }}</p>
            <div class="news-label" role="group" aria-labelledby="news-refresh-times-label" aria-describedby="news-settings-schedule-hint">
              <span id="news-refresh-times-label">{{ t('news.refreshTimes') }}</span>
              <div class="news-times">
                <div v-for="(_, index) in settings.refresh_times" :key="index" class="news-time">
                  <input v-model="settings.refresh_times[index]" type="time" required :data-testid="`news-refresh-time-${index}`" :aria-label="`${t('news.refreshTimes')} ${index + 1}`" class="news-field" />
                  <button type="button" :data-testid="`news-refresh-time-remove-${index}`" :disabled="settings.refresh_times.length === 1" :aria-label="`${t('news.removeRefreshTime')} ${settings.refresh_times[index]}`" @click="settings.refresh_times.splice(index, 1)"><X :size="15" aria-hidden="true" /></button>
                </div>
                <Button type="button" variant="outline" data-testid="news-refresh-time-add" @click="settings.refresh_times.push('')"><Plus :size="15" aria-hidden="true" />{{ t('news.addRefreshTime') }}</Button>
              </div>
            </div>
            <label class="news-label">{{ t('news.timezone') }}<input v-model="settings.timezone" data-testid="news-timezone" class="news-field" /></label>
          </div>
          <fieldset class="news-translation">
            <legend><Languages :size="17" aria-hidden="true" />{{ t('news.translationSettings') }}</legend>
            <div class="news-policy-fields">
              <label class="news-label">{{ t('news.targetLanguage') }}<input v-model="settings.target_language" class="news-field" /></label>
              <label class="news-check"><input v-model="settings.llm_enabled" data-testid="news-llm-enabled" type="checkbox" />{{ t('news.llmEnabled') }}</label>
              <label class="news-label">{{ t('news.llmProvider') }}
                <select v-model="settings.llm_provider" data-testid="news-llm-provider" class="news-field">
                  <option value="">{{ t('news.llmProviderDefault') }}</option>
                  <option v-for="provider in llmProviders" :key="provider.key" :value="provider.key">{{ provider.name }} · {{ provider.model }}{{ provider.is_default ? ` (${t('news.llmProviderIsDefault')})` : '' }}</option>
                </select>
              </label>
            </div>
          </fieldset>
          <fieldset class="news-translation">
            <legend><Trash2 :size="17" aria-hidden="true" />{{ t('news.retentionSettings') }}</legend>
            <div class="news-policy-fields">
              <label class="news-label">{{ t('news.retentionDays') }}
                <select v-model.number="settings.retention_days" data-testid="news-retention-days" aria-describedby="news-settings-retention-hint" class="news-field">
                  <option v-for="days in 7" :key="days" :value="days">{{ days }} {{ t(days === 1 ? 'news.day' : 'news.days') }}</option>
                  <option :value="90">90 {{ t('news.days') }} ({{ t('news.retentionDefault') }})</option>
                </select>
              </label>
              <p id="news-settings-retention-hint">{{ t('news.retentionHint') }}</p>
            </div>
          </fieldset>
          <div class="news-settings-submit"><Button type="submit" data-testid="news-settings-save" :disabled="savingSettings">{{ savingSettings ? t('news.saving') : t('news.saveSettings') }}</Button></div>
        </form>
      </section>
    </div>
  </main>
</template>

<style scoped src="./news-settings.css"></style>
