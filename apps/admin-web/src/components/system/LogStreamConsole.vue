<script setup lang="ts">
import {
  ArrowDown,
  ChevronRight,
  Download,
  Filter,
  Pause,
  Play,
  Sparkles,
  Trash2,
  X,
} from '@lucide/vue'
import { computed, nextTick, ref, watch } from 'vue'

import type {
  LogLevel,
  LogLevelSummary,
  LogQueryFilter,
  StructuredLogEntry,
} from '@/api/types/system-logs'
import { LOG_LEVELS } from '@/api/types/system-logs'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

const props = defineProps<{
  entries: StructuredLogEntry[]
  counts: LogLevelSummary
  bufferedCount: number
  capacity: number
  droppedEvicted: number
  filter: LogQueryFilter
  paused: boolean
  queuedCount: number
  laggedCount: number
  demoMode: boolean
  loading: boolean
}>()

const emit = defineEmits<{
  'update:filter': [patch: Partial<LogQueryFilter>]
  'clear-correlation': []
  'toggle-pause': []
  'scroll-pause': []
  'clear-view': []
  'export-jsonl': []
  'simulate-demo': []
}>()

const { t } = useI18n()
const expandedSeqs = ref<Set<number>>(new Set())
const consoleContainer = ref<HTMLElement | null>(null)
let programmaticScroll = false

async function scrollToBottom() {
  await nextTick()
  const el = consoleContainer.value
  if (!el) return
  programmaticScroll = true
  el.scrollTop = el.scrollHeight
  programmaticScroll = false
}

watch(
  () => [props.entries.length, props.entries[props.entries.length - 1]?.seq] as const,
  () => {
    if (!props.paused) {
      void scrollToBottom()
    }
  },
  { immediate: true },
)

watch(
  () => props.paused,
  (isPaused, wasPaused) => {
    if (wasPaused && !isPaused) {
      void scrollToBottom()
    }
  },
)

const SUBSYSTEMS = [
  'voice.ws', 'voice.vad', 'voice.asr', 'voice.speaker', 'voice.llm', 'voice.tts',
  'mcp.device', 'mcp.external', 'task_flow', 'notification', 'admin.api', 'system',
]

const hasCorrelationFilters = computed(() =>
  Boolean(
    props.filter.session_id ||
      props.filter.turn_id != null ||
      props.filter.request_id ||
      props.filter.task_id,
  ),
)

function toggleRow(seq: number) {
  const next = new Set(expandedSeqs.value)
  if (next.has(seq)) {
    next.delete(seq)
  } else {
    next.add(seq)
  }
  expandedSeqs.value = next
}

function onConsoleScroll(event: Event) {
  if (programmaticScroll) return
  const el = event.target as HTMLElement | null
  if (!el || props.paused) return
  const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight
  if (distanceFromBottom > 48) {
    emit('scroll-pause')
  }
}

function formatTimeMs(ms: number): string {
  const date = new Date(ms)
  if (Number.isNaN(date.getTime())) return '—'
  const hh = String(date.getHours()).padStart(2, '0')
  const mm = String(date.getMinutes()).padStart(2, '0')
  const ss = String(date.getSeconds()).padStart(2, '0')
  const mmm = String(date.getMilliseconds()).padStart(3, '0')
  return `${hh}:${mm}:${ss}.${mmm}`
}

const CORRELATIONS = [
  { key: 'session_id', testId: 'active-pill-session' },
  { key: 'turn_id', testId: 'active-pill-turn' },
  { key: 'request_id', testId: 'active-pill-request' },
  { key: 'task_id', testId: 'active-pill-task' },
] as const
</script>

<template>
  <section class="sys-panel log-panel">
    <header class="log-status">
      <span class="log-live" :data-paused="paused || undefined"><i aria-hidden="true" /><b data-testid="logs-stream-status">{{ paused ? t('system.logs.paused') : t('system.logs.live') }}</b></span>
      <span v-if="demoMode" data-testid="logs-demo-badge">{{ t('notifications.demoBadge') }}</span>
      <ul>
        <li data-level="ERROR">Error<b>{{ counts.error }}</b></li>
        <li data-level="WARN">Warn<b>{{ counts.warn }}</b></li>
        <li data-level="INFO">Info<b>{{ counts.info }}</b></li>
        <li data-level="DEBUG">Debug<b>{{ counts.debug }}</b></li>
      </ul>
      <span class="log-buffer">{{ t('system.logs.bufferUsage', { buffered: bufferedCount, capacity }) }}<template v-if="droppedEvicted > 0"> · {{ t('system.logs.evictedCount', { count: droppedEvicted }) }}</template></span>
    </header>

    <div class="log-toolbar">
      <input
        :value="filter.q ?? ''" type="search" data-testid="logs-search-input" class="admin-input"
        :aria-label="t('system.logs.searchPlaceholder')" :placeholder="t('system.logs.searchPlaceholder')"
        @input="emit('update:filter', { q: ($event.target as HTMLInputElement).value })"
      />
      <select
        :value="(filter.min_level ?? 'INFO').toUpperCase()" data-testid="logs-level-select" class="admin-input"
        :aria-label="t('system.logs.minLevel')" :title="t('system.logs.minLevel')"
        @change="emit('update:filter', { min_level: ($event.target as HTMLSelectElement).value as LogLevel })"
      >
        <option v-for="lvl in LOG_LEVELS" :key="lvl" :value="lvl">{{ lvl }}</option>
      </select>
      <select
        :value="filter.subsystem ?? ''" data-testid="logs-subsystem-select" class="admin-input" :aria-label="t('system.logs.allSubsystems')"
        @change="emit('update:filter', { subsystem: ($event.target as HTMLSelectElement).value || undefined })"
      >
        <option value="">{{ t('system.logs.allSubsystems') }}</option>
        <option v-for="subsystem in SUBSYSTEMS" :key="subsystem" :value="subsystem">{{ subsystem }}</option>
      </select>
      <div class="sys-actions">
        <button type="button" class="sys-button" data-testid="logs-toggle-pause" @click="emit('toggle-pause')">
          <component :is="paused ? Play : Pause" class="size-3.5" aria-hidden="true" />{{ paused ? t('system.logs.resumeStream', { count: queuedCount }) : t('system.logs.pauseStream') }}
        </button>
        <button v-if="demoMode" type="button" class="sys-button" data-testid="logs-simulate-demo" @click="emit('simulate-demo')"><Sparkles class="size-3.5" aria-hidden="true" />{{ t('system.logs.simulateDemo') }}</button>
        <button type="button" class="sys-button" data-testid="logs-export-jsonl" :disabled="entries.length === 0" @click="emit('export-jsonl')"><Download class="size-3.5" aria-hidden="true" />{{ t('system.logs.exportJsonl') }}</button>
        <button type="button" class="sys-button" data-testid="logs-clear" @click="emit('clear-view')"><Trash2 class="size-3.5" aria-hidden="true" />{{ t('system.logs.clearConsole') }}</button>
      </div>
    </div>

    <div v-if="hasCorrelationFilters" data-testid="logs-active-correlation" class="log-correlation">
      <Filter class="size-3.5" aria-hidden="true" />{{ t('system.logs.activeCorrelation') }}
      <template v-for="{ key, testId } in CORRELATIONS" :key="key">
        <span v-if="filter[key] != null && filter[key] !== ''" :data-testid="testId">
          <code>{{ key }}={{ filter[key] }}</code>
          <button type="button" :aria-label="`${t('system.logs.clearCorrelation')}: ${key}`" @click="emit('update:filter', { [key]: undefined })"><X class="size-3.5" aria-hidden="true" /></button>
        </span>
      </template>
      <button type="button" data-testid="logs-clear-correlation" class="log-clear-correlation" @click="emit('clear-correlation')">{{ t('system.logs.clearCorrelation') }}</button>
    </div>
    <p v-if="laggedCount > 0" role="status" data-testid="logs-lagged-banner" class="log-lagged">{{ t('system.logs.laggedNotice', { count: laggedCount }) }}</p>

    <div class="log-stream">
      <div ref="consoleContainer" data-testid="logs-entry-list" class="log-list" @scroll="onConsoleScroll">
        <p v-if="entries.length === 0" data-testid="logs-empty" class="log-empty">{{ loading ? t('common.loading') : t('system.logs.empty') }}</p>
        <div v-for="entry in entries" :key="entry.seq" :data-testid="`log-row-${entry.seq}`" class="log-entry" :data-level="entry.level" :data-open="expandedSeqs.has(entry.seq) || undefined">
          <div class="log-row" role="button" tabindex="0" :aria-expanded="expandedSeqs.has(entry.seq)" @click="toggleRow(entry.seq)" @keydown.enter="toggleRow(entry.seq)" @keydown.space.prevent="toggleRow(entry.seq)">
            <ChevronRight class="log-chevron" aria-hidden="true" />
            <time>{{ formatTimeMs(entry.timestamp_ms) }}</time>
            <span class="log-level">{{ entry.level }}</span>
            <span class="log-subsystem">{{ entry.subsystem }}</span>
            <span class="log-message">{{ entry.message }}<em v-if="entry.event">{{ entry.event }}</em></span>
            <span class="log-meta">
              <b v-if="entry.error_code">{{ entry.error_code }}</b>
              <span v-if="entry.session_id">{{ entry.session_id }}</span>
              <span v-if="entry.turn_id != null">#{{ entry.turn_id }}</span>
              <span v-if="entry.duration_ms != null" class="log-duration">{{ entry.duration_ms }} ms</span>
            </span>
          </div>

          <div v-if="expandedSeqs.has(entry.seq)" :data-testid="`log-detail-${entry.seq}`" class="log-detail">
            <div class="sys-actions">
              <button v-if="entry.session_id" type="button" class="sys-button" :data-testid="`filter-session-${entry.seq}`" @click.stop="emit('update:filter', { session_id: entry.session_id })">{{ t('system.logs.filterBySession', { id: entry.session_id }) }}</button>
              <button v-if="entry.turn_id != null" type="button" class="sys-button" :data-testid="`filter-turn-${entry.seq}`" @click.stop="emit('update:filter', { session_id: entry.session_id ?? undefined, turn_id: entry.turn_id })">{{ t('system.logs.filterByTurn', { id: entry.turn_id }) }}</button>
              <button v-if="entry.request_id" type="button" class="sys-button" :data-testid="`filter-request-${entry.seq}`" @click.stop="emit('update:filter', { request_id: entry.request_id })">{{ t('system.logs.filterByRequest', { id: entry.request_id }) }}</button>
              <button v-if="entry.task_id" type="button" class="sys-button" :data-testid="`filter-task-${entry.seq}`" @click.stop="emit('update:filter', { task_id: entry.task_id })">{{ t('system.logs.filterByTask', { id: entry.task_id }) }}</button>
            </div>
            <dl>
              <div><dt>seq</dt><dd>{{ entry.seq }}</dd></div>
              <div><dt>target</dt><dd>{{ entry.target }}</dd></div>
              <div v-if="entry.outcome"><dt>outcome</dt><dd>{{ entry.outcome }}</dd></div>
              <div v-if="entry.generation != null"><dt>generation</dt><dd>{{ entry.generation }}</dd></div>
              <div v-if="entry.agent_key"><dt>agent_key</dt><dd>{{ entry.agent_key }}</dd></div>
              <div v-if="entry.device_id != null"><dt>device_id</dt><dd>{{ entry.device_id }}</dd></div>
              <div v-if="entry.request_id"><dt>request_id</dt><dd>{{ entry.request_id }}</dd></div>
            </dl>
            <pre v-if="entry.fields && Object.keys(entry.fields).length > 0">{{ JSON.stringify(entry.fields, null, 2) }}</pre>
          </div>
        </div>
      </div>

      <div v-if="paused && queuedCount > 0" class="log-resume">
        <Button size="sm" data-testid="logs-floating-resume" @click="emit('toggle-pause')"><ArrowDown class="size-3.5" aria-hidden="true" />{{ t('system.logs.resumeStream', { count: queuedCount }) }}</Button>
      </div>
    </div>
  </section>
</template>

<style scoped src="./log-stream-console.css"></style>
