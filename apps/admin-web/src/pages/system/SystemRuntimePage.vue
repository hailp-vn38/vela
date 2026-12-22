<script setup lang="ts">
import { ArrowUpRight, RefreshCcw } from '@lucide/vue'
import { computed } from 'vue'
import { useRouter } from 'vue-router'

import SystemFreshnessNotice from '@/components/system/SystemFreshnessNotice.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import { useI18n } from '@/composables/useI18n'
import { reconnectSystemLive, useSystemLive } from '@/composables/useSystemLive'
import { formatBytes } from '@/lib/system-metrics'

const router = useRouter()
const { t } = useI18n()
const { snapshot: liveSnapshot, connection, freshness } = useSystemLive()
const status = computed(() => liveSnapshot.value?.status.summary ?? null)
const providers = computed(() => status.value?.providers)
const accounting = computed(() => status.value?.provider_runtime?.accounting)

// The server counts each configured provider in exactly one of these three states.
const states = computed(() => (['loaded', 'failed', 'stale'] as const).map(id => ({
  id, label: t(`system.runtime.${id}`), count: providers.value?.[id] ?? null,
})))
const cells = computed(() => states.value.flatMap(state =>
  Array.from({ length: state.count ?? 0 }, () => state)))

const usage = computed(() => [
  { id: 'sessions', label: t('system.sessions'), value: status.value?.sessions.active ?? '—', hint: t('system.runtime.sessionsHint') },
  { id: 'leases', label: t('system.activeLeases'), value: accounting.value?.active_leases ?? '—', hint: t('system.runtime.leasesHint') },
  { id: 'reserved', label: t('system.estimatedReservation'), value: formatBytes(accounting.value?.reserved_bytes), hint: t('system.runtime.reservedHint') },
])
</script>

<template>
  <section class="system-detail" data-testid="system-runtime-page">
    <SystemPageHeader page="runtime" :title="t('system.hub.runtimeTitle')" :description="t('system.runtime.description')">
      <template #actions>
        <SystemFreshnessNotice :freshness="freshness.status" />
        <button v-if="connection === 'reconnecting'" type="button" class="sys-button" data-testid="runtime-refresh-btn" @click="reconnectSystemLive">
          <RefreshCcw class="size-3.5 animate-spin motion-reduce:animate-none" aria-hidden="true" />{{ t('system.refresh') }}
        </button>
        <button type="button" class="sys-button" @click="router.push({ name: 'providers' })">{{ t('system.runtime.openProviders') }}<ArrowUpRight class="size-3.5" aria-hidden="true" /></button>
      </template>
    </SystemPageHeader>

    <div class="runtime-layout">
      <section class="sys-panel runtime-providers" aria-labelledby="runtime-providers-heading">
        <h2 id="runtime-providers-heading">{{ t('system.loadedProviders') }}</h2>
        <strong>{{ providers?.loaded ?? '—' }} / {{ providers?.configured ?? '—' }}</strong>
        <p>{{ providers?.configured === 0 ? t('system.runtime.none') : t('system.runtime.providersHint') }}</p>
        <div class="runtime-cells" aria-hidden="true"><span v-for="(cell, index) in cells" :key="index" :data-state="cell.id" :title="cell.label" /></div>
        <ul>
          <li v-for="state in states" :key="state.id"><i :data-state="state.id" aria-hidden="true" />{{ state.label }}<b>{{ state.count ?? '—' }}</b></li>
        </ul>
      </section>

      <section class="sys-panel" aria-labelledby="runtime-usage-heading">
        <header class="sys-panel-header"><div><h2 id="runtime-usage-heading">{{ t('system.runtime.usage') }}</h2></div></header>
        <dl class="runtime-usage">
          <div v-for="item in usage" :key="item.id"><dt>{{ item.label }}<small>{{ item.hint }}</small></dt><dd>{{ item.value }}</dd></div>
        </dl>
      </section>
    </div>
  </section>
</template>

<style scoped>
.runtime-layout { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 20px; }
.runtime-providers { display: flex; flex-direction: column; padding: 24px; }
.runtime-providers h2 { font-size: 14px; font-weight: 500; color: var(--muted-foreground); }
.runtime-providers > strong { margin-top: 4px; font-size: 52px; font-weight: 600; line-height: 1.1; letter-spacing: -.045em; font-variant-numeric: tabular-nums; }
.runtime-providers p { margin-top: 8px; font-size: 13px; color: var(--muted-foreground); }
.runtime-cells { display: grid; grid-template-columns: repeat(auto-fill, minmax(52px, 1fr)); gap: 6px; margin: 24px 0; }
.runtime-cells span { height: 52px; border-radius: 8px; }
[data-state="loaded"] { background: var(--success); }
[data-state="failed"] { background: repeating-linear-gradient(45deg, var(--danger) 0 6px, color-mix(in oklab, var(--danger) 65%, var(--card)) 6px 9px); }
[data-state="stale"] { border: 2px dashed var(--warning); background: color-mix(in oklab, var(--warning) 12%, var(--card)); }
.runtime-providers ul { display: flex; flex-wrap: wrap; gap: 8px 24px; margin-top: auto; font-size: 13px; color: var(--muted-foreground); }
.runtime-providers li { display: inline-flex; align-items: center; gap: 8px; }
.runtime-providers i { width: 12px; height: 12px; border-radius: 3px; }
.runtime-providers b { font-weight: 600; color: var(--foreground); }
.runtime-usage { padding: 4px 24px; }
.runtime-usage > div { display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 20px 0; }
.runtime-usage > div + div { border-top: 1px solid var(--border); }
.runtime-usage dt { font-size: 14px; font-weight: 500; }
.runtime-usage small { display: block; margin-top: 3px; font-size: 13px; font-weight: 400; line-height: 1.5; color: var(--muted-foreground); }
.runtime-usage dd { flex-shrink: 0; font-size: 26px; font-weight: 600; letter-spacing: -.03em; font-variant-numeric: tabular-nums; }
@media (max-width: 900px) { .runtime-layout { grid-template-columns: minmax(0, 1fr); } }
</style>
