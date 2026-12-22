<script setup lang="ts">
import { Activity } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { formatApiError } from '@/api/errors'
import type { LlmUsageBucket, LlmUsageRange } from '@/api/llm-usage'
import { inferenceApi } from '@/api/inference-api'
import type {
  InferenceApiKey,
  InferenceApiUsage,
  InferenceApiUsageCounts,
} from '@/api/types/inference-api'
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import { Button } from '@/components/ui/button'
import UsageBarChart from '@/components/usage/UsageBarChart.vue'
import { compactNumber, localeTag } from '@/components/usage/usageFormat'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'

import InferenceApiTabs from './InferenceApiTabs.vue'

const MAX_BREAKDOWN_ROWS = 10
const RANGES: LlmUsageRange[] = ['24h', '7d', '30d']
const rangeKeys: Record<LlmUsageRange, MessageKey> = {
  '24h': 'inferenceApi.usage.range.24h',
  '7d': 'inferenceApi.usage.range.7d',
  '30d': 'inferenceApi.usage.range.30d',
}
const EMPTY_COUNTS: InferenceApiUsageCounts = {
  requests: 0,
  failures: 0,
  unknown_usage: 0,
  input_tokens: 0,
  output_tokens: 0,
  cached_input_tokens: 0,
  reasoning_tokens: 0,
  input_characters: 0,
}

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()

const range = computed<LlmUsageRange>(() => RANGES.find((item) => item === route.query.range) ?? '24h')
const keyId = computed(() => (typeof route.query.key_id === 'string' ? route.query.key_id : ''))
const bucket = computed<LlmUsageBucket>(() => (range.value === '24h' ? 'hour' : 'day'))

const keys = ref<InferenceApiKey[]>([])
const usage = ref<InferenceApiUsage | null>(null)
const loading = ref(false)
const error = ref('')
let controller: AbortController | undefined

const numberFormat = computed(() => new Intl.NumberFormat(localeTag(locale.value)))
const percentFormat = computed(() => new Intl.NumberFormat(localeTag(locale.value), { style: 'percent', maximumFractionDigits: 1 }))
const totals = computed(() => usage.value?.totals ?? EMPTY_COUNTS)
const isEmpty = computed(() => !!usage.value && totals.value.requests === 0)
const failureRate = computed(() => (totals.value.requests === 0 ? 0 : totals.value.failures / totals.value.requests))
const errorTone = computed(() => {
  if (failureRate.value > 0.2) return 'text-danger'
  if (failureRate.value > 0.05) return 'text-amber-600 dark:text-amber-400'
  return 'text-foreground'
})

const keyOptions = computed(() =>
  keys.value.map((key) => ({
    id: key.id,
    label: key.revoked_at === null ? key.name : `${key.name} ${t('inferenceApi.usage.revokedSuffix')}`,
  })),
)

const cards = computed(() => {
  const counts = totals.value
  const full = (value: number) => numberFormat.value.format(value)
  return [
    {
      key: 'requests',
      label: t('providerDetail.usage.requests'),
      value: compactNumber(counts.requests),
      title: full(counts.requests),
      tone: 'text-foreground',
      sub: counts.unknown_usage > 0 ? t('inferenceApi.usage.unknownNote', { count: full(counts.unknown_usage) }) : '',
    },
    {
      key: 'errors',
      label: t('inferenceApi.usage.errorRate'),
      value: percentFormat.value.format(failureRate.value),
      title: `${full(counts.failures)} / ${full(counts.requests)}`,
      tone: errorTone.value,
      sub: '',
    },
    {
      key: 'input',
      label: t('providerDetail.usage.inputTokens'),
      value: compactNumber(counts.input_tokens),
      title: full(counts.input_tokens),
      tone: 'text-foreground',
      sub: [
        t('inferenceApi.usage.cachedSub', { count: compactNumber(counts.cached_input_tokens) }),
        ...(counts.input_characters > 0
          ? [t('inferenceApi.usage.speechSub', { count: compactNumber(counts.input_characters) })]
          : []),
      ].join(' · '),
    },
    {
      key: 'output',
      label: t('providerDetail.usage.outputTokens'),
      value: compactNumber(counts.output_tokens),
      title: full(counts.output_tokens),
      tone: 'text-foreground',
      sub: t('inferenceApi.usage.reasoningSub', { count: compactNumber(counts.reasoning_tokens) }),
    },
  ]
})

interface BreakdownRow {
  id: string
  label: string
  revoked: boolean
  requests: number
  tokens: number
  share: number
  /** Set on by-key rows: clicking them sets the key filter. */
  filterKeyId?: string
}

function tokensOf(counts: InferenceApiUsageCounts) {
  return counts.input_tokens + counts.output_tokens
}

function toBreakdown(
  items: { id: string; label: string; revoked: boolean; counts: InferenceApiUsageCounts; filterKeyId?: string }[],
): BreakdownRow[] {
  const grandTotal = tokensOf(totals.value)
  const share = (tokens: number) => (grandTotal === 0 ? 0 : Math.min(100, (tokens / grandTotal) * 100))
  const sorted = [...items].sort((a, b) => tokensOf(b.counts) - tokensOf(a.counts))
  const rows: BreakdownRow[] = sorted.slice(0, MAX_BREAKDOWN_ROWS).map((item) => {
    const tokens = tokensOf(item.counts)
    return {
      id: item.id,
      label: item.label,
      revoked: item.revoked,
      requests: item.counts.requests,
      tokens,
      share: share(tokens),
      filterKeyId: item.filterKeyId,
    }
  })
  const rest = sorted.slice(MAX_BREAKDOWN_ROWS)
  if (rest.length) {
    const tokens = rest.reduce((sum, item) => sum + tokensOf(item.counts), 0)
    rows.push({
      id: '__other',
      label: t('inferenceApi.usage.other', { count: rest.length }),
      revoked: false,
      requests: rest.reduce((sum, item) => sum + item.counts.requests, 0),
      tokens,
      share: share(tokens),
    })
  }
  return rows
}

const breakdowns = computed(() => [
  {
    key: 'key',
    title: t('inferenceApi.usage.byKey'),
    rows: toBreakdown((usage.value?.by_key ?? []).map((item) => ({
      id: item.key_id,
      label: item.name,
      revoked: item.revoked,
      counts: item.counts,
      filterKeyId: item.key_id,
    }))),
    mono: false,
  },
  {
    key: 'model',
    title: t('inferenceApi.usage.byModel'),
    rows: toBreakdown((usage.value?.by_model ?? []).map((item) => ({
      id: item.model_id,
      label: item.model_id,
      revoked: false,
      counts: item.counts,
    }))),
    mono: true,
  },
])

function patchQuery(patch: Record<string, string | undefined>) {
  void router.replace({ query: { ...route.query, ...patch } })
}

function setRange(value: LlmUsageRange) {
  patchQuery({ range: value })
}

function setKey(id: string) {
  patchQuery({ key_id: id || undefined })
}

async function loadKeys() {
  try {
    keys.value = (await inferenceApi.listKeys({ includeRevoked: true })).keys
  } catch (cause) {
    error.value = formatApiError(cause)
  }
}

async function load() {
  controller?.abort()
  const pending = new AbortController()
  controller = pending
  loading.value = true
  error.value = ''
  try {
    const response = await inferenceApi.usage(
      { range: range.value, bucket: bucket.value, keyId: keyId.value || undefined },
      pending.signal,
    )
    usage.value = response.usage
  } catch (cause) {
    if (!pending.signal.aborted) error.value = formatApiError(cause)
  } finally {
    if (!pending.signal.aborted) loading.value = false
  }
}

onMounted(() => void loadKeys())
watch([range, keyId], () => void load(), { immediate: true })
onBeforeUnmount(() => controller?.abort())
</script>

<template>
  <section class="space-y-4" data-testid="inference-api-usage-page">
    <DirectoryHero tone="inference" :eyebrow="t('inferenceApi.eyebrow')" :title="t('inferenceApi.usage.title')" :intro="t('inferenceApi.intro')" :stats="[]" />
    <InferenceApiTabs />

    <div class="sticky top-0 z-10 flex flex-wrap items-center gap-2 bg-background/90 py-2 backdrop-blur" data-usage-toolbar>
      <div role="group" :aria-label="t('inferenceApi.usage.rangeLabel')" class="inline-flex rounded-lg border border-border bg-muted/40 p-0.5">
        <button
          v-for="item in RANGES"
          :key="item"
          type="button"
          :data-usage-range="item"
          :aria-pressed="range === item"
          class="rounded-md px-3 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
          :class="range === item ? 'bg-background text-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'"
          @click="setRange(item)"
        >
          {{ t(rangeKeys[item]) }}
        </button>
      </div>
      <label class="flex items-center gap-2 text-xs text-muted-foreground">
        {{ t('inferenceApi.usage.keyFilter') }}
        <select :value="keyId" class="admin-input w-56" data-usage-key-filter @change="setKey(($event.target as HTMLSelectElement).value)">
          <option value="">{{ t('inferenceApi.usage.allKeys') }}</option>
          <option v-for="option in keyOptions" :key="option.id" :value="option.id">{{ option.label }}</option>
        </select>
      </label>
    </div>

    <p v-if="error" role="alert" class="rounded-lg border border-danger/30 bg-danger/10 p-3 text-sm text-danger">{{ error || t('inferenceApi.usage.loadFailed') }}</p>

    <div v-if="!usage && loading" role="status" aria-busy="true" :aria-label="t('inferenceApi.usage.chartTitle')" data-inference-usage-skeleton class="space-y-4">
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <div v-for="index in 4" :key="index" class="card-shimmer studio-panel h-[88px]" aria-hidden="true" />
      </div>
      <div class="card-shimmer studio-panel h-64" aria-hidden="true" />
    </div>

    <div v-else-if="usage" data-usage-page-body :aria-busy="loading ? 'true' : 'false'" class="space-y-4 transition-opacity" :class="loading ? 'opacity-60' : ''">
      <section class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4" :aria-label="t('inferenceApi.usage.title')">
        <article v-for="card in cards" :key="card.key" :data-usage-kpi="card.key" :title="card.title" class="studio-panel p-3.5">
          <p class="text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">{{ card.label }}</p>
          <p class="mt-1 text-2xl font-semibold tabular-nums" :class="card.tone">{{ card.value }}</p>
          <p v-if="card.sub" class="mt-1 text-xs text-muted-foreground">{{ card.sub }}</p>
        </article>
      </section>

      <section v-if="isEmpty" class="studio-panel flex flex-col items-center gap-3 p-8 text-center" data-usage-empty>
        <span class="inline-flex size-11 items-center justify-center rounded-full bg-muted/60 text-muted-foreground">
          <Activity class="size-5" aria-hidden="true" />
        </span>
        <p class="text-sm font-medium">{{ t('inferenceApi.usage.empty') }}</p>
        <Button variant="outline" size="sm" @click="router.push({ name: 'inference-api' })">{{ t('inferenceApi.usage.emptyAction') }}</Button>
      </section>

      <template v-else>
        <section class="studio-panel relative space-y-3 p-4" data-usage-chart-panel>
          <h2 class="text-sm font-semibold">{{ t('inferenceApi.usage.chartTitle') }}</h2>
          <UsageBarChart :series="usage.series" :bucket="bucket" :locale="locale" />
          <div v-if="loading" class="card-shimmer pointer-events-none absolute inset-0 rounded-xl opacity-30" aria-hidden="true" />
        </section>

        <div class="grid gap-4 lg:grid-cols-2">
          <section v-for="section in breakdowns" :key="section.key" class="studio-panel space-y-2 p-4" :data-usage-breakdown="section.key">
            <h2 class="text-sm font-semibold">{{ section.title }}</h2>
            <div class="hidden grid-cols-[minmax(0,1.4fr)_90px_90px_minmax(0,1fr)] gap-3 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground md:grid">
              <span>{{ t('inferenceApi.usage.colName') }}</span>
              <span class="text-right">{{ t('inferenceApi.usage.colRequests') }}</span>
              <span class="text-right">{{ t('inferenceApi.usage.colTokens') }}</span>
              <span />
            </div>
            <ul class="divide-y divide-border/60">
              <li v-for="row in section.rows" :key="row.id">
                <component
                  :is="row.filterKeyId ? 'button' : 'div'"
                  :type="row.filterKeyId ? 'button' : undefined"
                  :data-usage-key-row="row.filterKeyId"
                  :aria-pressed="row.filterKeyId ? row.filterKeyId === keyId : undefined"
                  class="grid w-full grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-3 gap-y-1.5 py-2 text-left text-xs md:grid-cols-[minmax(0,1.4fr)_90px_90px_minmax(0,1fr)]"
                  :class="[
                    row.filterKeyId ? 'rounded-md px-2 hover:bg-muted/40 focus-visible:outline-2 focus-visible:outline-ring' : '',
                    row.filterKeyId && row.filterKeyId === keyId ? 'bg-muted/60' : '',
                  ]"
                  @click="row.filterKeyId && setKey(row.filterKeyId)"
                >
                  <span class="flex min-w-0 items-center gap-2" :class="section.mono ? 'font-mono' : 'font-medium'">
                    <span class="truncate">{{ row.label }}</span>
                    <span v-if="row.revoked" class="shrink-0 rounded bg-muted px-1.5 py-0.5 font-sans text-[10px] text-muted-foreground">{{ t('inferenceApi.usage.revokedBadge') }}</span>
                  </span>
                  <span class="text-right tabular-nums text-muted-foreground">{{ numberFormat.format(row.requests) }}</span>
                  <span class="text-right tabular-nums text-muted-foreground">{{ numberFormat.format(row.tokens) }}</span>
                  <span class="col-span-3 block h-1.5 overflow-hidden rounded-full bg-muted md:col-span-1">
                    <span class="block h-full rounded-full bg-cyan-500" :style="{ width: `${row.share}%` }" />
                  </span>
                </component>
              </li>
            </ul>
          </section>
        </div>
      </template>
    </div>
  </section>
</template>
