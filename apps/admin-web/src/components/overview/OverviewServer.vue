<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import CpuTrace from '@/components/system/CpuTrace.vue'
import SystemFreshnessNotice from '@/components/system/SystemFreshnessNotice.vue'
import { useI18n } from '@/composables/useI18n'
import { useSystemLive } from '@/composables/useSystemLive'
import { diskUsedBytes, formatBytes, formatPercent, percentageOf } from '@/lib/system-metrics'

const { t } = useI18n()
const { snapshot, cpuHistory, freshness } = useSystemLive()
const resources = computed(() => snapshot.value?.resources ?? null)
const status = computed(() => snapshot.value?.status.summary ?? null)

const meters = computed(() => {
  const { system, storage } = resources.value ?? {}
  const diskUsed = diskUsedBytes(storage)
  return [
    { id: 'memory', label: t('overview.server.memory'), used: system?.memory_used_bytes, total: system?.memory_total_bytes },
    { id: 'storage', label: t('overview.server.storage'), used: diskUsed, total: storage?.total_bytes },
  ].map((meter) => {
    const percent = percentageOf(meter.used, meter.total)
    return { ...meter, percent, level: (percent ?? 0) >= 90 ? 'high' : 'normal' }
  })
})
const facts = computed(() => {
  const process = resources.value?.process
  const { database, providers } = status.value ?? {}
  return [
    { id: 'process', label: t('overview.server.process'), value: process ? `${formatBytes(process.rss_bytes)} · ${formatPercent(process.cpu_percent)} CPU` : '—' },
    {
      id: 'database', label: t('overview.server.database'),
      value: !database ? '—' : !database.enabled ? t('system.deck.disabled') : t(database.status === 'ready' ? 'overview.ready' : 'overview.notReady'),
    },
    { id: 'providers', label: t('overview.server.providers'), value: `${providers?.loaded ?? '—'} / ${providers?.configured ?? '—'}` },
  ]
})
</script>

<template>
  <section aria-labelledby="overview-server-title" data-testid="overview-server">
    <header class="overview-heading">
      <h2 id="overview-server-title">{{ t('overview.server.title') }}</h2>
      <RouterLink to="/system">{{ t('overview.server.open') }}</RouterLink>
    </header>
    <div class="server">
      <div>
        <p class="cpu">
          <strong>{{ formatPercent(resources?.system.cpu_percent) }}</strong> {{ t('overview.server.cpu') }}<template v-if="resources?.system.logical_cores">, {{ t('overview.server.cores', { count: resources.system.logical_cores }) }}</template>
        </p>
        <SystemFreshnessNotice :freshness="freshness.resources" />
        <CpuTrace class="trace-frame" :values="cpuHistory" :interval-ms="resources?.sample_interval_ms ?? 5000" />
      </div>
      <dl>
        <div v-for="meter in meters" :key="meter.id">
          <dt>{{ meter.label }}</dt>
          <dd>{{ formatPercent(meter.percent) }}</dd>
          <dd class="meter" role="meter" :aria-label="meter.label" aria-valuemin="0" aria-valuemax="100" :aria-valuenow="meter.percent ?? undefined">
            <i :data-level="meter.level" :style="{ width: `${meter.percent ?? 0}%` }" />
          </dd>
          <dd class="detail">{{ formatBytes(meter.used) }} / {{ formatBytes(meter.total) }}</dd>
        </div>
        <div v-for="fact in facts" :key="fact.id"><dt>{{ fact.label }}</dt><dd>{{ fact.value }}</dd></div>
      </dl>
    </div>
  </section>
</template>

<style scoped>
.server { display: grid; grid-template-columns: minmax(0, 1.9fr) minmax(280px, 1fr); gap: 32px 56px; padding-top: 14px; border-top: 1px solid var(--border); }
.cpu { font-size: 15px; color: var(--muted-foreground); }
.cpu strong { font-size: 40px; font-weight: 600; line-height: 1.1; letter-spacing: -.035em; color: var(--foreground); font-variant-numeric: tabular-nums; }
.trace-frame { margin-top: 22px; }
.trace-frame :deep(.trace-empty) { padding-bottom: 28px; }
dl > div { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 0 16px; padding: 12px 0; font-size: 14px; }
dl > div + div { border-top: 1px solid var(--border); }
dt { color: var(--muted-foreground); }
dd { font-weight: 500; font-variant-numeric: tabular-nums; }
.meter { grid-column: 1 / -1; overflow: hidden; height: 6px; margin: 9px 0 7px; border-radius: 4px; background: color-mix(in oklab, var(--primary) 16%, var(--background)); }
.meter i { display: block; height: 100%; border-radius: 0 4px 4px 0; background: var(--primary); transition: width 600ms ease-out; }
.meter i[data-level="high"] { background: var(--danger); }
.detail { grid-column: 1 / -1; font-size: 13px; font-weight: 400; color: var(--muted-foreground); }
@media (max-width: 960px) { .server { grid-template-columns: minmax(0, 1fr); } }
@media (prefers-reduced-motion: reduce) { .meter i { transition: none; } }
</style>
