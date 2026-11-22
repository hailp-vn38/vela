<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'

import { formatApiError } from '@/api/errors'
import { llmUsageApi, type LlmUsageRange, type LlmUsageSourceBreakdown, type ProviderUsageReport } from '@/api/llm-usage'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'

const props = defineProps<{ providerKey: string }>()
const { t, locale } = useI18n()
const range = ref<LlmUsageRange>('24h')
const report = ref<ProviderUsageReport | null>(null)
const loading = ref(false)
const error = ref('')
let controller: AbortController | undefined

const counts = computed(() => report.value?.totals)
const unknownPercent = computed(() => {
  const totals = counts.value
  if (!totals || totals.requests === 0) return 0
  return Math.min(100, Math.round((totals.usage_unknown / totals.requests) * 100))
})
const numberFormat = computed(() => new Intl.NumberFormat(locale.value === 'vi' ? 'vi-VN' : 'en-US'))
const chartBars = computed(() => {
  const points = report.value?.series ?? []
  const max = Math.max(1, ...points.map((point) => point.counts.input_tokens + point.counts.output_tokens))
  const gap = 5
  const width = points.length ? (720 - gap * (points.length - 1)) / points.length : 0
  return points.map((point, index) => {
    const input = point.counts.input_tokens
    const output = point.counts.output_tokens
    const scale = 170 / max
    const inputHeight = input * scale
    const outputHeight = output * scale
    const x = index * (width + gap)
    return {
      x,
      width,
      inputY: 190 - inputHeight,
      inputHeight,
      outputY: 190 - inputHeight - outputHeight,
      outputHeight,
      label: new Date(point.period_start * 1000).toLocaleString(locale.value === 'vi' ? 'vi-VN' : 'en-US', {
        month: 'short', day: 'numeric', ...(range.value === '24h' ? { hour: '2-digit' as const } : {}),
      }),
    }
  })
})
const breakdownModels = computed(() => report.value?.by_model ?? [])
const breakdownSources = computed(() => report.value?.by_source ?? [])
const sourceKeys: Record<LlmUsageSourceBreakdown['source'], MessageKey> = {
  voice: 'providerHealth.source.voice',
  job: 'providerHealth.source.job',
  wiki_chat: 'providerHealth.source.wiki_chat',
  memory: 'providerHealth.source.memory',
  diagnostic: 'providerHealth.source.diagnostic',
  inference_api: 'providerHealth.source.inference_api',
  other: 'providerHealth.source.other',
}

async function load() {
  controller?.abort()
  const pending = new AbortController()
  controller = pending
  loading.value = true
  error.value = ''
  try {
    report.value = await llmUsageApi.providerUsage(
      props.providerKey,
      range.value,
      range.value === '24h' ? 'hour' : 'day',
      pending.signal,
    )
  } catch (cause) {
    if (!pending.signal.aborted) {
      error.value = formatApiError(cause)
      report.value = null
    }
  } finally {
    if (!pending.signal.aborted) loading.value = false
  }
}

watch([() => props.providerKey, range], () => void load(), { immediate: true })
onBeforeUnmount(() => controller?.abort())

function sourceLabel(source: LlmUsageSourceBreakdown['source']) {
  return t(sourceKeys[source])
}
</script>

<template>
  <section class="space-y-4" data-provider-usage>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-sm font-semibold">{{ t('providerDetail.tab.usage') }}</h2>
      <label class="flex items-center gap-2 text-xs text-muted-foreground">
        {{ t('providerDetail.usage.range') }}
        <select v-model="range" class="admin-input w-28" data-usage-range>
          <option value="24h">24h</option>
          <option value="7d">7d</option>
          <option value="30d">30d</option>
        </select>
      </label>
    </div>

    <div v-if="loading" role="status" aria-busy="true" class="space-y-3" :aria-label="t('providerDetail.usage.loading')">
      <span class="sr-only">{{ t('providerDetail.usage.loading') }}</span>
      <div class="card-shimmer studio-panel space-y-3 p-4" aria-hidden="true">
        <div class="h-4 w-1/3 rounded bg-muted/60" />
        <div class="h-3 w-2/3 rounded bg-muted/40" />
      </div>
    </div>
    <p v-else-if="error" role="alert" class="rounded-lg border border-danger/30 bg-danger/10 p-3 text-sm text-danger">{{ t('providerDetail.usage.failed') }}</p>
    <p v-else-if="!counts || counts.requests === 0" data-usage-empty class="studio-panel p-8 text-center text-sm text-muted-foreground">{{ t('providerDetail.usage.empty') }}</p>
    <template v-else>
      <section class="grid gap-3 sm:grid-cols-2 xl:grid-cols-4" aria-label="Usage summary">
        <article v-for="item in [
          { key: 'requests', label: t('providerDetail.usage.requests'), value: counts.requests },
          { key: 'input', label: t('providerDetail.usage.inputTokens'), value: counts.input_tokens },
          { key: 'output', label: t('providerDetail.usage.outputTokens'), value: counts.output_tokens },
          { key: 'unknown', label: t('providerDetail.usage.unknownPercent'), value: `${unknownPercent}%` },
        ]" :key="item.key" class="studio-panel p-3.5">
          <p class="text-xs text-muted-foreground">{{ item.label }}</p>
          <p class="mt-1 text-xl font-semibold tabular-nums">{{ typeof item.value === 'number' ? numberFormat.format(item.value) : item.value }}</p>
        </article>
      </section>

      <section class="studio-panel space-y-3 p-4">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <h3 class="text-sm font-semibold">{{ t(range === '24h' ? 'providerDetail.usage.hourly' : 'providerDetail.usage.daily') }}</h3>
          <div class="flex items-center gap-3 text-xs text-muted-foreground">
            <span class="inline-flex items-center gap-1.5"><i class="size-2 rounded-sm bg-sky-500" />{{ t('providerDetail.usage.input') }}</span>
            <span class="inline-flex items-center gap-1.5"><i class="size-2 rounded-sm bg-violet-500" />{{ t('providerDetail.usage.output') }}</span>
          </div>
        </div>
        <div class="overflow-x-auto">
          <svg viewBox="0 0 720 220" role="img" :aria-label="t('providerDetail.usage.chartLabel')" class="h-56 min-w-[680px] w-full">
            <line x1="0" y1="190" x2="720" y2="190" class="stroke-border" />
            <g v-for="(bar, index) in chartBars" :key="index">
              <rect :x="bar.x" :y="bar.inputY" :width="bar.width" :height="bar.inputHeight" rx="2" class="fill-sky-500" />
              <rect :x="bar.x" :y="bar.outputY" :width="bar.width" :height="bar.outputHeight" rx="2" class="fill-violet-500" />
              <text v-if="chartBars.length <= 12 || index % Math.ceil(chartBars.length / 12) === 0" :x="bar.x + bar.width / 2" y="210" text-anchor="middle" class="fill-muted-foreground text-[9px]">{{ bar.label }}</text>
            </g>
          </svg>
        </div>
      </section>

      <div class="grid gap-4 xl:grid-cols-2">
        <section class="studio-panel space-y-2 p-4">
          <h3 class="text-sm font-semibold">{{ t('providerDetail.usage.model') }}</h3>
          <p v-if="!breakdownModels.length" class="text-xs text-muted-foreground">{{ t('providerDetail.usage.empty') }}</p>
          <ul v-else class="divide-y divide-border/60 text-xs">
            <li v-for="item in breakdownModels" :key="item.model" class="flex items-center justify-between gap-3 py-2">
              <span class="truncate font-mono">{{ item.model || '—' }}</span>
              <span class="shrink-0 tabular-nums text-muted-foreground">{{ t('providerDetail.usage.requestsShort', { count: numberFormat.format(item.counts.requests) }) }} · {{ t('providerDetail.usage.tokensShort', { count: numberFormat.format(item.counts.input_tokens + item.counts.output_tokens) }) }}</span>
            </li>
          </ul>
        </section>
        <section class="studio-panel space-y-2 p-4">
          <h3 class="text-sm font-semibold">{{ t('providerDetail.usage.source') }}</h3>
          <p v-if="!breakdownSources.length" class="text-xs text-muted-foreground">{{ t('providerDetail.usage.empty') }}</p>
          <ul v-else class="divide-y divide-border/60 text-xs">
            <li v-for="item in breakdownSources" :key="item.source" class="flex items-center justify-between gap-3 py-2">
              <span>{{ sourceLabel(item.source) }}</span>
              <span class="tabular-nums text-muted-foreground">{{ numberFormat.format(item.counts.requests) }}</span>
            </li>
          </ul>
        </section>
      </div>
    </template>
  </section>
</template>
