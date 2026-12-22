<script setup lang="ts">
import { ArrowRight, Bell, Bot, Check, Cpu, Database, KeyRound, RefreshCcw, ShieldCheck, SlidersHorizontal, Terminal, TriangleAlert, Workflow } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { assistantApi, type AssistantSettings } from '@/api/assistant'
import ResourceStatCard from '@/components/system/ResourceStatCard.vue'
import SystemFreshnessNotice from '@/components/system/SystemFreshnessNotice.vue'
import SystemMap from '@/components/system/SystemMap.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import { useI18n } from '@/composables/useI18n'
import { reconnectSystemLive, useSystemLive } from '@/composables/useSystemLive'
import { diskUsedBytes, formatBytes, formatPercent, percentageOf } from '@/lib/system-metrics'
import { beginSystemLayout } from '@/router/system-scroll'

const { t, formatDateTime } = useI18n()
const { snapshot: liveSnapshot, cpuHistory, connection, freshness } = useSystemLive()
const resources = computed(() => liveSnapshot.value?.resources ?? null)
const status = computed(() => liveSnapshot.value?.status.summary ?? null)
const assistantSummary = ref<AssistantSettings | null>(null)
const controller = new AbortController()
const finishInitialLayout = beginSystemLayout()

/** Each thing that keeps the server from being fully ready, with the page that explains it. */
const issues = computed(() => {
  const summary = status.value
  if (!summary) return connection.value === 'connecting' ? [] : [{ text: t('system.issue.noStatus'), to: '/system/transport' }]
  const found: { text: string; to: string }[] = []
  const { providers, database } = summary
  if (freshness.value.status !== 'fresh') found.push({ text: t('system.issue.staleStatus'), to: '/system/transport' })
  if (summary.status !== 'ready') found.push({ text: t('system.issue.notReady'), to: '/system/logs' })
  if (database.enabled && database.status !== 'ready') found.push({ text: t('system.issue.database'), to: '/system/logs' })
  const { configured, loaded, failed, stale } = providers
  if (configured == null || loaded == null || failed == null || stale == null) {
    found.push({ text: t('system.issue.providersUnknown'), to: '/system/runtime' })
  } else {
    if (failed > 0) found.push({ text: t('system.issue.providersFailed', { count: failed }), to: '/system/runtime' })
    if (stale > 0) found.push({ text: t('system.issue.providersStale', { count: stale }), to: '/system/runtime' })
    if (!failed && !stale && loaded < configured)
      found.push({ text: t('system.issue.providersMissing', { count: configured - loaded }), to: '/system/runtime' })
  }
  return found
})
const systemState = computed(() => issues.value.length ? 'attention' : status.value ? 'ready' : 'checking')
const headline = computed(() => systemState.value === 'attention'
  ? t('system.deck.attention', { count: issues.value.length })
  : t(systemState.value === 'ready' ? 'system.deck.ready' : 'system.deck.checking'))
const connectionLabel = computed(() => t(`system.deck.${connection.value}`))

const resourceState = computed(() => freshness.value.resources === 'fresh'
  ? '' : t(freshness.value.resources === 'stale' ? 'system.stale' : 'system.unavailable'))
const sampledAtLabel = computed(() => {
  const sampled = resources.value && Date.parse(resources.value.sampled_at)
  return sampled && Number.isFinite(sampled) ? formatDateTime(new Date(sampled)) : '—'
})
const memoryPercentage = computed(() =>
  percentageOf(resources.value?.system.memory_used_bytes, resources.value?.system.memory_total_bytes))
const diskUsed = computed(() => diskUsedBytes(resources.value?.storage))
const diskPercentage = computed(() => percentageOf(diskUsed.value, resources.value?.storage.total_bytes))
const missing = (value: unknown) => resourceState.value || (value == null ? t('system.unavailable') : '')

const assistantDetail = computed(() => {
  if (!assistantSummary.value) return ''
  const state = t(assistantSummary.value.enabled ? 'system.deck.enabled' : 'system.deck.disabled')
  return `${state} · ${assistantSummary.value.agent_key || '—'}`
})
const moduleGroups = computed(() => [
  {
    id: 'observe', title: t('system.deck.observe'), modules: [
      { id: 'runtime', testId: 'system-open-runtime', icon: Cpu, title: t('system.hub.runtimeTitle'), description: t('system.hub.runtimeDesc'),
        detail: `${t('system.estimatedReservation')}: ${formatBytes(status.value?.provider_runtime?.accounting.reserved_bytes)}` },
      { id: 'logs', testId: 'system-open-logs', icon: Terminal, title: t('system.logs.title'), description: t('system.hub.logsDesc'), detail: '' },
      { id: 'transport', testId: 'system-open-transport', icon: Workflow, title: t('system.deck.transport'), description: t('system.hub.transportDesc'), detail: '' },
    ],
  },
  {
    id: 'assist', title: t('system.deck.intelligence'), modules: [
      { id: 'assistant', testId: 'system-open-assistant', icon: Bot, title: t('system.deck.assistant'), description: t('system.hub.assistantDesc'), detail: assistantDetail.value },
      { id: 'mcp', testId: 'system-open-mcp-settings', icon: KeyRound, title: t('system.deck.mcp'), description: t('system.hub.mcpDesc'), detail: '' },
      { id: 'notifications', testId: 'system-open-notification-settings', icon: Bell, title: t('system.deck.notifications'), description: t('system.hub.notificationsDesc'), detail: '' },
    ],
  },
  {
    id: 'operate', title: t('system.deck.operations'), modules: [
      { id: 'settings', testId: 'system-open-settings', icon: SlidersHorizontal, title: t('system.settings.title'), description: t('system.settings.cardDesc'), detail: '' },
      { id: 'security', testId: 'system-open-security', icon: ShieldCheck, title: t('system.hub.securityTitle'), description: t('system.hub.securityDesc'), detail: '' },
      { id: 'backup', testId: 'system-open-backup', icon: Database, title: t('system.hub.backupTitle'), description: t('system.hub.backupDesc'), detail: '' },
    ],
  },
])

async function loadAssistantSummary() {
  try {
    if (!assistantApi.settings) return
    const summary = await assistantApi.settings(controller.signal)
    if (!controller.signal.aborted) assistantSummary.value = summary
  } catch {
    // Non-blocking summary on System Hub
  }
}

onMounted(() => {
  void Promise.allSettled([loadAssistantSummary()]).then(async () => {
    await nextTick()
    finishInitialLayout()
  })
})
onBeforeUnmount(() => {
  finishInitialLayout()
  controller.abort()
})
</script>

<template>
  <section class="system-detail" data-testid="system-hub">
    <SystemPageHeader page="overview" :title="t('system.deck.title')" :description="t('system.deck.subtitle')">
      <template v-if="connection === 'reconnecting'" #actions>
        <button type="button" class="sys-button" data-testid="system-refresh" @click="reconnectSystemLive">
          <RefreshCcw class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />{{ t('system.refresh') }}
        </button>
      </template>
    </SystemPageHeader>

    <section class="control-room" :data-state="systemState" data-testid="system-status-strip" :aria-label="t('system.deck.status')">
      <header class="room-heading">
        <span class="room-mark" aria-hidden="true"><component :is="systemState === 'attention' ? TriangleAlert : systemState === 'ready' ? Check : RefreshCcw" class="size-5" /></span>
        <div class="room-copy">
          <h2>{{ headline }}</h2>
          <p v-if="systemState !== 'attention'">{{ t(systemState === 'ready' ? 'system.deck.readyDesc' : 'system.deck.checkingDesc') }}</p>
          <ul v-else class="room-issues">
            <li v-for="issue in issues" :key="issue.text"><RouterLink :to="issue.to">{{ issue.text }}<ArrowRight class="size-3.5" aria-hidden="true" /></RouterLink></li>
          </ul>
        </div>
        <div class="room-connection" :data-connection="connection">
          <span><i aria-hidden="true" />{{ connectionLabel }}</span>
          <SystemFreshnessNotice :freshness="freshness.status" />
        </div>
      </header>
      <SystemMap :status="status" :resources="resources" :assistant="assistantSummary" :cpu-history="cpuHistory"
        :live="connection === 'live' && freshness.status === 'fresh'" />
    </section>

    <section aria-labelledby="resource-heading">
      <header class="deck-heading">
        <h2 id="resource-heading">{{ t('system.deck.telemetry') }}</h2>
        <RouterLink to="/system/monitor" data-testid="system-open-monitor" class="deck-link">{{ t('system.hub.openDetail') }}<ArrowRight class="size-4" aria-hidden="true" /></RouterLink>
      </header>
      <div class="resource-grid">
        <RouterLink to="/system/monitor" class="resource-link">
          <ResourceStatCard :title="t('system.deck.cpu')" :value="formatPercent(resources?.system.cpu_percent)"
            :detail="`${t('system.logicalCores')}: ${resources?.system.logical_cores ?? '—'}`"
            :percentage="resources?.system.cpu_percent" :state="missing(resources?.system.cpu_percent)" />
        </RouterLink>
        <RouterLink to="/system/monitor" class="resource-link">
          <ResourceStatCard :title="t('system.deck.memory')" :value="formatPercent(memoryPercentage)"
            :detail="`${formatBytes(resources?.system.memory_used_bytes)} / ${formatBytes(resources?.system.memory_total_bytes)}`"
            :percentage="memoryPercentage" :state="missing(memoryPercentage)" />
        </RouterLink>
        <RouterLink to="/system/monitor" class="resource-link">
          <ResourceStatCard :title="t('system.deck.storage')" :value="formatPercent(diskPercentage)"
            :detail="`${formatBytes(diskUsed)} / ${formatBytes(resources?.storage.total_bytes)}`"
            :percentage="diskPercentage" :state="missing(diskPercentage)" />
        </RouterLink>
        <RouterLink to="/system/monitor" class="resource-link">
          <ResourceStatCard :title="t('system.deck.process')" :value="formatBytes(resources?.process.rss_bytes)"
            :detail="`${t('system.processCpu')}: ${formatPercent(resources?.process.cpu_percent)}`" :state="missing(resources?.process.rss_bytes)" />
        </RouterLink>
      </div>
      <p class="telemetry-footer" :data-live="freshness.resources === 'fresh'">
        <SystemFreshnessNotice :freshness="freshness.resources" />{{ t('system.deck.sampled', { time: sampledAtLabel }) }}
      </p>
    </section>

    <div class="module-groups">
      <section v-for="group in moduleGroups" :key="group.id" class="module-group" :aria-labelledby="`module-heading-${group.id}`">
        <header class="deck-heading"><h2 :id="`module-heading-${group.id}`">{{ group.title }}</h2></header>
        <div class="module-list">
          <RouterLink v-for="module in group.modules" :key="module.id" :to="`/system/${module.id}`" :data-system-card="module.id" :data-testid="module.testId" class="module-link">
            <component :is="module.icon" class="module-icon" aria-hidden="true" />
            <div>
              <h3>{{ module.title }}</h3>
              <p>{{ module.description }}</p>
              <span v-if="module.detail" class="module-detail">{{ module.detail }}</span>
            </div>
            <ArrowRight class="module-arrow" aria-hidden="true" />
          </RouterLink>
        </div>
      </section>
    </div>
  </section>
</template>

<style scoped src="./system-view.css"></style>
