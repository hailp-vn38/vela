<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'

import { llmUsageApi, type LlmUsageCounts, type LlmUsageSummary } from '@/api/llm-usage'
import { compactNumber } from '@/components/usage/usageFormat'
import { useI18n } from '@/composables/useI18n'
import { useAdminStore } from '@/stores/admin'

/** Which models did the talking this week. `refreshKey` reloads the numbers when it changes. */
const props = defineProps<{ enabled: boolean; refreshKey: number }>()
const { t } = useI18n()
const admin = useAdminStore()

const LIMIT = 5
const summary = ref<LlmUsageSummary | null>(null)
const failed = ref(false)
let controller: AbortController | undefined

async function load() {
  controller?.abort()
  if (!props.enabled) return
  const current = controller = new AbortController()
  try {
    summary.value = await llmUsageApi.summary('7d', current.signal)
    failed.value = false
  } catch (cause) {
    if (!current.signal.aborted) failed.value = true
  }
}
watch(() => [props.enabled, props.refreshKey], () => void load(), { immediate: true })
onBeforeUnmount(() => controller?.abort())

const tokens = (counts: LlmUsageCounts) => counts.input_tokens + counts.output_tokens
const sum = (items: LlmUsageSummary['items'], pick: (counts: LlmUsageCounts) => number) =>
  items.reduce((total, item) => total + pick(item.counts), 0)

const view = computed(() => {
  if (!summary.value) return null
  const items = [...summary.value.items].sort((a, b) => tokens(b.counts) - tokens(a.counts))
  const rest = items.slice(LIMIT)
  const rows = items.slice(0, LIMIT).map(item => ({
    id: item.provider_key, name: admin.getProvider(item.provider_key)?.name ?? item.provider_key,
    tokens: tokens(item.counts), requests: item.counts.requests,
  }))
  if (rest.length) {
    rows.push({ id: '', name: t('overview.usage.other', { count: rest.length }), tokens: sum(rest, tokens), requests: sum(rest, c => c.requests) })
  }
  return {
    rows, peak: Math.max(1, ...rows.map(row => row.tokens)),
    tokens: sum(items, tokens), requests: sum(items, c => c.requests), failures: sum(items, c => c.failed_requests),
  }
})
</script>

<template>
  <section aria-labelledby="overview-usage-title" data-testid="overview-usage">
    <header class="overview-heading"><h2 id="overview-usage-title">{{ t('overview.usage.title') }}</h2></header>
    <p v-if="failed && !view" class="note">{{ t('providerDetail.usage.failed') }}</p>
    <div v-else-if="!view" class="card-shimmer h-48 rounded-xl bg-surface" />
    <p v-else-if="!view.requests" class="note">{{ t('providerDetail.usage.empty') }}</p>
    <template v-else>
      <p class="total"><strong>{{ compactNumber(view.tokens) }}</strong> {{ t('overview.usage.tokens') }}</p>
      <p class="sub">
        {{ t('overview.usage.requests', { count: compactNumber(view.requests) }) }}<template v-if="view.failures">, <span>{{ t('overview.usage.failures', { count: compactNumber(view.failures) }) }}</span></template>
      </p>
      <ul>
        <li v-for="row in view.rows" :key="row.id" :title="`${row.name}: ${t('overview.usage.requests', { count: row.requests.toLocaleString() })}`">
          <RouterLink v-if="row.id && admin.getProvider(row.id)" :to="`/providers/${encodeURIComponent(row.id)}`" class="name">{{ row.name }}</RouterLink>
          <span v-else class="name">{{ row.name }}</span>
          <b>{{ compactNumber(row.tokens) }}</b>
          <span class="bar" aria-hidden="true"><i :style="{ width: `${(row.tokens / view.peak) * 100}%` }" /></span>
        </li>
      </ul>
    </template>
  </section>
</template>

<style scoped>
.note { padding: 28px 0; border-top: 1px solid var(--border); font-size: 14px; color: var(--muted-foreground); }
.total { padding-top: 14px; border-top: 1px solid var(--border); font-size: 15px; color: var(--muted-foreground); }
.total strong { font-size: 40px; font-weight: 600; line-height: 1.1; letter-spacing: -.035em; color: var(--foreground); }
.sub { font-size: 13px; color: var(--muted-foreground); }
.sub span { color: var(--danger-foreground); }
ul { display: grid; gap: 14px; margin-top: 20px; }
li { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 6px 16px; font-size: 13px; }
.name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
a.name:hover { color: var(--primary); text-decoration: underline; text-underline-offset: 3px; }
a.name:focus-visible { outline: 2px solid var(--ring); }
b { font-weight: 500; font-variant-numeric: tabular-nums; }
.bar { grid-column: 1 / -1; height: 6px; }
.bar i { display: block; min-width: 2px; height: 100%; border-radius: 0 4px 4px 0; background: var(--primary); }
</style>
