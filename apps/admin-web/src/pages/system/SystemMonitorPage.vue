<script setup lang="ts">
import { RefreshCcw } from '@lucide/vue'
import { computed } from 'vue'

import CpuTrace from '@/components/system/CpuTrace.vue'
import SystemFreshnessNotice from '@/components/system/SystemFreshnessNotice.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import UsageBar from '@/components/system/UsageBar.vue'
import { useI18n } from '@/composables/useI18n'
import { reconnectSystemLive, useSystemLive } from '@/composables/useSystemLive'
import { diskUsedBytes, formatBytes, formatPercent, percentageOf } from '@/lib/system-metrics'

const { t, formatDateTime } = useI18n()
const { snapshot: liveSnapshot, cpuHistory, connection, freshness } = useSystemLive()
const resources = computed(() => liveSnapshot.value?.resources ?? null)
const intervalMs = computed(() => resources.value?.sample_interval_ms ?? 5000)

const sampledAtLabel = computed(() => {
  const sampled = resources.value && Date.parse(resources.value.sampled_at)
  return sampled && Number.isFinite(sampled) ? formatDateTime(new Date(sampled)) : '—'
})
const cpuStats = computed(() => {
  const samples = cpuHistory.value
  return {
    average: samples.length ? samples.reduce((sum, value) => sum + value, 0) / samples.length : null,
    peak: samples.length ? Math.max(...samples) : null,
  }
})

const memory = computed(() => {
  const { memory_total_bytes: total, memory_used_bytes: used } = resources.value?.system ?? {}
  if (percentageOf(used, total) == null) return []
  const vela = Math.min(resources.value?.process.rss_bytes ?? 0, used!)
  return [
    { label: t('system.monitor.vela'), bytes: vela, tone: 'strong' as const },
    { label: t('system.monitor.otherApps'), bytes: used! - vela, tone: 'soft' as const },
    { label: t('system.monitor.free'), bytes: Math.max(0, total! - used!), tone: 'empty' as const },
  ]
})
const memoryPercentage = computed(() =>
  percentageOf(resources.value?.system.memory_used_bytes, resources.value?.system.memory_total_bytes))

const diskUsed = computed(() => diskUsedBytes(resources.value?.storage))
const diskPercentage = computed(() => percentageOf(diskUsed.value, resources.value?.storage.total_bytes))
const disk = computed(() => diskPercentage.value == null ? [] : [
  { label: t('system.monitor.used'), bytes: diskUsed.value!, tone: 'strong' as const },
  { label: t('system.monitor.free'), bytes: resources.value!.storage.available_bytes!, tone: 'empty' as const },
])

const hostDetails = computed(() => [
  { label: t('system.logicalCores'), value: resources.value?.system.logical_cores ?? '—' },
  { label: t('system.hub.processId'), value: resources.value?.process.pid ?? '—' },
  { label: t('system.processCpu'), value: formatPercent(resources.value?.process.cpu_percent) },
  { label: t('system.monitor.processMemory'), value: formatBytes(resources.value?.process.rss_bytes) },
  { label: t('system.hub.samplingInterval'), value: t('system.hub.everySeconds', { seconds: Math.round(intervalMs.value / 1000) }) },
  { label: t('system.lastUpdated'), value: sampledAtLabel.value },
])
</script>

<template>
  <section class="system-detail" data-testid="system-monitor-page">
    <SystemPageHeader page="monitor" :title="t('system.hub.monitorTitle')" :description="t('system.monitor.description')">
      <template #actions>
        <SystemFreshnessNotice :freshness="freshness.resources" />
        <button v-if="connection === 'reconnecting'" type="button" class="sys-button" data-testid="monitor-refresh-btn" @click="reconnectSystemLive">
          <RefreshCcw class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />{{ t('system.refresh') }}
        </button>
      </template>
    </SystemPageHeader>

    <section class="sys-panel cpu-panel" aria-labelledby="cpu-heading">
      <div class="cpu-reading">
        <h2 id="cpu-heading">{{ t('system.deck.cpu') }}</h2>
        <strong>{{ formatPercent(resources?.system.cpu_percent) }}</strong>
        <dl>
          <div><dt>{{ t('system.monitor.average') }}</dt><dd>{{ formatPercent(cpuStats.average) }}</dd></div>
          <div><dt>{{ t('system.monitor.peak') }}</dt><dd>{{ formatPercent(cpuStats.peak) }}</dd></div>
        </dl>
        <p>{{ t('system.monitor.traceHint') }}</p>
      </div>
      <CpuTrace :values="cpuHistory" :interval-ms="intervalMs" />
    </section>

    <div class="usage-grid">
      <UsageBar :title="t('system.deck.memory')" :value="formatPercent(memoryPercentage)" :total="formatBytes(resources?.system.memory_total_bytes)" :parts="memory" />
      <UsageBar :title="t('system.deck.storage')" :value="formatPercent(diskPercentage)" :total="formatBytes(resources?.storage.total_bytes)" :parts="disk" />
    </div>

    <section class="sys-panel" aria-labelledby="host-heading">
      <header class="sys-panel-header"><div><h2 id="host-heading">{{ t('system.hub.hostDetailsTitle') }}</h2></div></header>
      <dl class="sys-facts">
        <div v-for="fact in hostDetails" :key="fact.label"><dt>{{ fact.label }}</dt><dd>{{ fact.value }}</dd></div>
      </dl>
    </section>
  </section>
</template>

<style scoped>
.cpu-panel { display: grid; grid-template-columns: 210px minmax(0, 1fr); gap: 32px; padding: 24px 28px; }
.cpu-reading { display: flex; flex-direction: column; }
.cpu-reading h2 { font-size: 14px; font-weight: 500; color: var(--muted-foreground); }
.cpu-reading > strong { margin-top: 4px; font-size: 52px; font-weight: 600; line-height: 1.1; letter-spacing: -.045em; font-variant-numeric: tabular-nums; }
.cpu-reading dl { margin-top: 20px; font-size: 13px; }
.cpu-reading dl > div { display: flex; justify-content: space-between; padding: 8px 0; border-top: 1px solid var(--border); }
.cpu-reading dt { color: var(--muted-foreground); }
.cpu-reading dd { font-weight: 500; font-variant-numeric: tabular-nums; }
.cpu-reading p { margin-top: auto; padding-top: 10px; font-size: 12px; line-height: 1.5; color: var(--muted-foreground); }
.usage-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 20px; }
@media (max-width: 900px) {
  .cpu-panel { grid-template-columns: minmax(0, 1fr); gap: 24px; padding: 20px; }
  .usage-grid { grid-template-columns: minmax(0, 1fr); }
}
</style>
