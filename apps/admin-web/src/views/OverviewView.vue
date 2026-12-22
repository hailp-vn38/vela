<script setup lang="ts">
import { RefreshCw } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'

import OverviewAgents from '@/components/overview/OverviewAgents.vue'
import OverviewAttention from '@/components/overview/OverviewAttention.vue'
import OverviewServer from '@/components/overview/OverviewServer.vue'
import OverviewUsage from '@/components/overview/OverviewUsage.vue'
import { pipelineStages } from '@/components/overview/pipeline'
import SignalPath from '@/components/overview/SignalPath.vue'
import { useAttention } from '@/components/overview/useAttention'
import { localeTag } from '@/components/usage/usageFormat'
import { useI18n } from '@/composables/useI18n'
import { reconnectSystemLive, useSystemLive } from '@/composables/useSystemLive'
import { formatUptime } from '@/lib/system-metrics'
import { useAdminStore } from '@/stores/admin'
import { useAuthStore } from '@/stores/auth'

const { t, locale } = useI18n()
const admin = useAdminStore()
const auth = useAuthStore()
const { snapshot, connection } = useSystemLive()

const status = computed(() => snapshot.value?.status.summary ?? null)
const activeSessions = computed(() => status.value?.sessions.active ?? null)
const catalogKnown = computed(() => auth.hasAdminAccess && !admin.loading && !admin.error)
const stages = computed(() => pipelineStages(admin.providers, admin.templates))
const attention = useAttention(stages, catalogKnown)

const now = ref(new Date())
let clock: number | undefined
onMounted(() => { clock = window.setInterval(() => { now.value = new Date() }, 60_000) })
onBeforeUnmount(() => window.clearInterval(clock))
const greeting = computed(() => {
  const hour = now.value.getHours()
  return t(hour < 12 ? 'overview.greeting.morning' : hour < 18 ? 'overview.greeting.afternoon' : 'overview.greeting.evening')
})

/** The page opens with the one thing worth knowing; suggestions alone do not count as trouble. */
const headline = computed(() => {
  const problems = attention.value.filter(item => item.tone !== 'info').length
  if (problems) return t('overview.headline.attention', { count: problems })
  if (!status.value) return t('overview.headline.checking')
  return activeSessions.value ? t('overview.headline.talking', { count: activeSessions.value }) : t('overview.headline.quiet')
})
const inventory = computed(() => [
  { to: '/agents', count: admin.agents.length, label: t('nav.agents') },
  { to: '/devices', count: admin.devices.length, label: t('nav.devices') },
  { to: '/templates', count: admin.templates.length, label: t('nav.templates') },
  { to: '/providers', count: admin.providers.length, label: t('nav.providers') },
])
const serverFacts = computed(() => {
  if (!status.value) return []
  const checkedAt = snapshot.value?.status.checked_at
  return [
    t('overview.uptime', { time: formatUptime(status.value.uptime_seconds, t) }),
    t('overview.version', { version: status.value.version }),
    ...(checkedAt ? [t('overview.lastChecked', { time: new Date(checkedAt).toLocaleTimeString(localeTag(locale.value)) })] : []),
  ]
})

/* The live stream refreshes itself; the button reloads the catalog and usage, and skips the wait of a reconnecting stream. */
const refreshing = ref(false)
const refreshKey = ref(0)
async function refresh() {
  reconnectSystemLive()
  if (!auth.hasAdminAccess || refreshing.value) return
  refreshing.value = true
  refreshKey.value += 1
  try {
    await admin.refreshAll()
  } finally {
    refreshing.value = false
  }
}
</script>

<template>
  <div class="overview">
    <header class="opening" :data-split="attention.length > 0">
      <div>
        <p class="greeting">{{ greeting }}</p>
        <h1 aria-live="polite">{{ headline }}</h1>
        <ul class="inventory" :aria-label="t('overview.inventory')">
          <li v-for="item in inventory" :key="item.to">
            <RouterLink :to="item.to"><b>{{ catalogKnown ? item.count : '—' }}</b> {{ item.label }}</RouterLink>
          </li>
        </ul>
        <div class="facts">
          <span class="stream" :data-connection="connection"><i aria-hidden="true" />{{ t(`system.deck.${connection}`) }}</span>
          <span v-for="fact in serverFacts" :key="fact">{{ fact }}</span>
          <button type="button" data-testid="overview-refresh" :disabled="refreshing || (!auth.hasAdminAccess && connection !== 'reconnecting')" @click="refresh">
            <RefreshCw class="size-3.5" :class="refreshing || connection === 'reconnecting' ? 'animate-spin motion-reduce:animate-none' : ''" aria-hidden="true" />{{ t('common.refresh') }}
          </button>
        </div>
      </div>
      <OverviewAttention v-if="attention.length" :items="attention" />
    </header>

    <SignalPath :stages="stages" :known="catalogKnown" :active-sessions="activeSessions" :health="snapshot?.provider_health ?? null" />

    <div class="pair">
      <OverviewAgents :known="catalogKnown" />
      <OverviewUsage :enabled="auth.hasAdminAccess" :refresh-key="refreshKey" />
    </div>

    <OverviewServer />
  </div>
</template>

<style scoped>
.overview { display: grid; gap: 48px; padding: 20px 12px 40px; }
.opening { display: grid; gap: 32px 64px; align-items: end; }
.opening[data-split="true"] { grid-template-columns: minmax(0, 1.5fr) minmax(300px, 1fr); }
.greeting { font-size: 15px; color: var(--muted-foreground); }
h1 { max-width: 18ch; margin-top: 6px; font-size: clamp(34px, 4.4vw, 60px); font-weight: 600; line-height: 1.08; letter-spacing: -.03em; text-wrap: balance; }
.inventory { display: flex; flex-wrap: wrap; gap: 6px 26px; margin-top: 22px; font-size: 16px; color: var(--muted-foreground); }
.inventory b { font-weight: 600; color: var(--foreground); font-variant-numeric: tabular-nums; }
.inventory a { text-decoration: underline; text-decoration-color: var(--border); text-underline-offset: 5px; }
.inventory a:hover { color: var(--foreground); text-decoration-color: var(--primary); }
.facts { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 20px; margin-top: 16px; font-size: 13px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
.stream { display: inline-flex; align-items: center; gap: 8px; }
.stream i { width: 8px; height: 8px; border-radius: 50%; background: var(--muted-foreground); }
.stream[data-connection="live"] i { background: var(--success); }
.stream[data-connection="reconnecting"] i { background: var(--warning); }
.facts button { display: inline-flex; align-items: center; gap: 6px; padding: 4px 0; font-weight: 500; color: var(--primary); cursor: pointer; }
.facts button:hover { text-decoration: underline; text-underline-offset: 3px; }
.facts button:disabled { opacity: .6; cursor: default; }
.inventory a:focus-visible, .facts button:focus-visible { outline: 2px solid var(--ring); outline-offset: 3px; border-radius: 4px; }
.pair { display: grid; grid-template-columns: minmax(0, 1.9fr) minmax(280px, 1fr); gap: 48px 56px; }

.overview :deep(.overview-heading) { display: flex; align-items: baseline; justify-content: space-between; gap: 16px; padding-bottom: 12px; }
.overview :deep(.overview-heading h2) { font-size: 20px; font-weight: 600; letter-spacing: -.02em; }
.overview :deep(.overview-heading a) { flex: none; font-size: 13px; font-weight: 500; color: var(--primary); }
.overview :deep(.overview-heading a:hover) { text-decoration: underline; text-underline-offset: 3px; }

@media (max-width: 960px) {
  .overview { gap: 36px; padding: 12px 4px 32px; }
  .opening[data-split="true"], .pair { grid-template-columns: minmax(0, 1fr); }
}
</style>
