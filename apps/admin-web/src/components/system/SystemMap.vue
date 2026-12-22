<script setup lang="ts">
import { Bot, Boxes, Database, HardDrive, Radio } from '@lucide/vue'
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import type { AssistantSettings } from '@/api/assistant'
import type { SystemResources, SystemStatus } from '@/api/types/system'
import { useI18n } from '@/composables/useI18n'
import { formatBytes, formatPercent, formatUptime } from '@/lib/system-metrics'
import CpuTrace from './CpuTrace.vue'

/** What talks to the server, the server, and what it depends on. Every node is a live reading. */
const props = defineProps<{
  status: SystemStatus | null
  resources: SystemResources | null
  assistant: AssistantSettings | null
  cpuHistory: readonly number[]
  live: boolean
}>()
const { t } = useI18n()

type Tone = 'ok' | 'bad' | 'idle'
const providers = computed(() => props.status?.providers)
const accounting = computed(() => props.status?.provider_runtime?.accounting)

const clients = computed(() => [
  {
    id: 'sessions', to: '/system/runtime', icon: Radio, label: t('system.map.sessions'),
    value: String(props.status?.sessions.active ?? '—'),
    note: props.status ? t(props.status.sessions.active > 0 ? 'system.map.sessionsActive' : 'system.map.sessionsNone') : '',
    tone: ((props.status?.sessions.active ?? 0) > 0 ? 'ok' : 'idle') as Tone,
  },
  {
    id: 'assistant', to: '/system/assistant', icon: Bot, label: t('system.deck.assistant'),
    value: props.assistant ? t(props.assistant.enabled ? 'system.deck.enabled' : 'system.deck.disabled') : '—',
    note: props.assistant?.enabled ? t('system.map.connections', { count: props.assistant.active_connections }) : '',
    tone: (props.assistant?.enabled && props.assistant.active_connections > 0 ? 'ok' : 'idle') as Tone,
  },
])

const providerNode = computed(() => {
  const current = providers.value
  const failed = current?.failed ?? 0
  const stale = current?.stale ?? 0
  const note = failed > 0 ? t('system.deck.failed', { count: failed })
    : stale > 0 ? t('system.deck.staleProviders', { count: stale })
      : current?.loaded != null ? t('system.map.providersLoaded') : ''
  const tone: Tone = current?.loaded == null || current.configured == null ? 'idle'
    : failed || stale || current.loaded < current.configured ? 'bad' : 'ok'
  return { note, tone }
})

const dependencies = computed(() => {
  const database = props.status?.database
  return [
    {
      id: 'providers', to: '/system/runtime', icon: Boxes, label: t('system.providers'),
      value: `${providers.value?.loaded ?? '—'} / ${providers.value?.configured ?? '—'}`, ...providerNode.value,
    },
    {
      id: 'database', to: '/system/transport', icon: Database, label: t('system.database'),
      value: !database ? '—' : !database.enabled ? t('system.deck.disabled') : database.status === 'ready' ? t('system.deck.dbReady') : t('system.unavailable'),
      note: 'SQLite', tone: (!database?.enabled ? 'idle' : database.status === 'ready' ? 'ok' : 'bad') as Tone,
    },
    {
      id: 'reservation', to: '/system/runtime', icon: HardDrive, label: t('system.map.reserved'),
      value: formatBytes(accounting.value?.reserved_bytes),
      note: accounting.value ? t('system.map.leases', { count: accounting.value.active_leases }) : '',
      tone: ((accounting.value?.active_leases ?? 0) > 0 ? 'ok' : 'idle') as Tone,
    },
  ]
})
const coreTone = computed<Tone>(() => !props.status ? 'idle' : props.status.status === 'ready' ? 'ok' : 'bad')

// Each wire ends at the vertical middle of its node; rows in a column share one height.
function wires(count: number, towardsCore: boolean) {
  return Array.from({ length: count }, (_, i) => {
    const y = ((i + 0.5) / count) * 100
    return towardsCore ? `M0 ${y}C55 ${y} 45 50 100 50` : `M0 50C55 50 45 ${y} 100 ${y}`
  })
}
</script>

<template>
  <div class="map" :data-live="live">
    <div class="map-column">
      <RouterLink v-for="node in clients" :key="node.id" :to="node.to" class="map-node" :data-tone="node.tone">
        <component :is="node.icon" class="map-icon" aria-hidden="true" />
        <span class="map-label">{{ node.label }}</span><strong>{{ node.value }}</strong><small>{{ node.note }}</small>
      </RouterLink>
    </div>
    <svg class="map-wires" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      <g v-for="(d, i) in wires(clients.length, true)" :key="i" :data-tone="clients[i]!.tone"><path :d="d" /><path :d="d" class="map-flow" /></g>
    </svg>
    <RouterLink to="/system/monitor" class="map-core" :data-tone="coreTone">
      <span class="map-core-name">{{ t('system.map.server') }}<span>{{ status?.version ? `v${status.version}` : '—' }}</span></span>
      <strong data-testid="system-uptime">{{ formatUptime(status?.uptime_seconds, t) }}</strong>
      <small>{{ t('system.map.uptime') }}</small>
      <CpuTrace compact :values="cpuHistory" :interval-ms="resources?.sample_interval_ms ?? 5000" />
      <span class="map-core-foot"><span>CPU {{ formatPercent(resources?.system.cpu_percent) }}</span><span>PID {{ resources?.process.pid ?? '—' }}</span></span>
    </RouterLink>
    <svg class="map-wires" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      <g v-for="(d, i) in wires(dependencies.length, false)" :key="i" :data-tone="dependencies[i]!.tone"><path :d="d" /><path :d="d" class="map-flow" /></g>
    </svg>
    <div class="map-column">
      <RouterLink v-for="node in dependencies" :key="node.id" :to="node.to" class="map-node" :data-tone="node.tone">
        <component :is="node.icon" class="map-icon" aria-hidden="true" />
        <span class="map-label">{{ node.label }}</span><strong>{{ node.value }}</strong><small>{{ node.note }}</small>
      </RouterLink>
    </div>
  </div>
</template>

<style scoped>
.map { display: grid; grid-template-columns: minmax(0, 1fr) minmax(40px, 110px) minmax(240px, 1.15fr) minmax(40px, 110px) minmax(0, 1fr); align-items: stretch; }
[data-tone="ok"] { --tone: var(--success); --tone-text: var(--success-foreground); }
[data-tone="bad"] { --tone: var(--warning); --tone-text: var(--warning-foreground); }
[data-tone="idle"] { --tone: color-mix(in oklab, var(--muted-foreground) 55%, transparent); --tone-text: var(--muted-foreground); }
.map-column { display: grid; grid-auto-rows: minmax(0, 1fr); }
.map-node { display: grid; grid-template-columns: 18px auto minmax(0, 1fr); align-content: center; align-items: baseline; align-self: center; gap: 0 10px; margin-block: 4px; padding: 7px 14px; border: 1px solid var(--border); border-radius: 10px; background: var(--card); transition: border-color 160ms, transform 160ms; }
.map-node:hover, .map-core:hover { border-color: var(--primary); }
.map-icon { grid-row: span 2; align-self: center; width: 18px; height: 18px; color: var(--tone-text); }
.map-label { grid-column: 2 / -1; font-size: 12px; line-height: 1.5; color: var(--muted-foreground); }
.map-node strong { font-size: 15px; font-weight: 600; line-height: 1.35; letter-spacing: -.02em; font-variant-numeric: tabular-nums; }
.map-node small { font-size: 12px; line-height: 1.5; color: var(--tone-text); }
.map-wires { width: 100%; height: 100%; overflow: visible; }
.map-wires path { fill: none; stroke: color-mix(in oklab, var(--tone) 35%, var(--border)); stroke-width: 1.5; vector-effect: non-scaling-stroke; }
.map-wires .map-flow { stroke: none; }
.map[data-live="true"] g:not([data-tone="idle"]) .map-flow { stroke: var(--tone); stroke-width: 2.5; stroke-linecap: round; stroke-dasharray: 1 22; animation: map-flow 1.6s linear infinite; }
.map-core { display: flex; flex-direction: column; align-self: center; padding: 12px 16px 10px; border: 1px solid color-mix(in oklab, var(--tone) 55%, var(--border)); border-radius: 14px; background: var(--card); box-shadow: 0 0 0 4px color-mix(in oklab, var(--tone) 10%, transparent); transition: border-color 160ms; }
.map-core-name { display: flex; justify-content: space-between; font-size: 13px; font-weight: 600; }
.map-core-name span { font-weight: 400; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
.map-core > strong { margin-top: 6px; font-size: 26px; font-weight: 600; line-height: 1.1; letter-spacing: -.04em; font-variant-numeric: tabular-nums; }
.map-core > small { margin: 1px 0 6px; font-size: 12px; color: var(--muted-foreground); }
.map-core-foot { display: flex; justify-content: space-between; margin-top: 6px; font-size: 12px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
.map a:focus-visible { outline: 2px solid var(--primary); outline-offset: 3px; }
@keyframes map-flow { to { stroke-dashoffset: -23; } }
@media (max-width: 1279px) {
  .map { grid-template-columns: minmax(0, 1fr); gap: 12px; }
  .map-wires { display: none; }
  .map-core { order: -1; }
  .map-column { grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px; }
  .map-node { align-self: stretch; margin-block: 0; }
  .map-node small { grid-column: 2 / -1; }
  .map-icon { grid-row: span 3; align-self: start; }
}
@media (max-width: 559px) { .map-node:nth-child(3) { grid-column: 1 / -1; } }
@media (prefers-reduced-motion: reduce) { .map .map-flow { animation: none !important; } }
</style>
