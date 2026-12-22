<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import { presentDevicePresence } from '@/components/devices/devicePresence'
import { useI18n } from '@/composables/useI18n'
import { useAdminStore } from '@/stores/admin'

/** Each agent with the devices it speaks through. */
defineProps<{ known: boolean }>()
const { t, locale } = useI18n()
const admin = useAdminStore()

const AGENT_LIMIT = 6
const DEVICE_LIMIT = 4
const rows = computed(() => admin.agents.slice(0, AGENT_LIMIT).map((agent) => {
  const devices = admin.devicesForAgent(agent.id)
  return {
    id: agent.id,
    name: agent.name,
    template: admin.getDefaultTemplate(agent.id)?.name,
    devices: devices.slice(0, DEVICE_LIMIT).map((device) => {
      const blocked = device.admission !== 'enabled'
      const presence = presentDevicePresence(device.presence, locale.value)
      return { id: device.id, name: device.name, state: blocked ? 'blocked' : presence.state, label: blocked ? t('overview.agents.blocked') : presence.label }
    }),
    more: Math.max(0, devices.length - DEVICE_LIMIT),
  }
}))
</script>

<template>
  <section aria-labelledby="overview-agents-title" data-testid="overview-agents">
    <header class="overview-heading">
      <h2 id="overview-agents-title">{{ t('nav.agents') }}</h2>
      <RouterLink v-if="known && admin.agents.length" to="/agents">{{ t('overview.agents.viewAll', { count: admin.agents.length }) }}</RouterLink>
    </header>
    <div v-if="!known" class="space-y-3"><div v-for="index in 4" :key="index" class="card-shimmer h-14 rounded-xl bg-surface" /></div>
    <RouterLink v-else-if="!rows.length" to="/agents" class="empty">{{ t('overview.agents.empty') }}</RouterLink>
    <ul v-else class="roster">
      <li v-for="agent in rows" :key="agent.id">
        <RouterLink :to="`/agents/${encodeURIComponent(agent.id)}`">
          <div class="who"><strong>{{ agent.name }}</strong><small>{{ agent.template ?? t('overview.agents.noTemplate') }}</small></div>
          <ul class="devices">
            <li v-for="device in agent.devices" :key="device.id" :data-state="device.state" :title="`${device.name}: ${device.label}`">
              <i aria-hidden="true" /><span>{{ device.name }}</span><span class="sr-only">{{ device.label }}</span>
            </li>
            <li v-if="agent.more" class="more">+{{ agent.more }}</li>
            <li v-if="!agent.devices.length" class="more">{{ t('overview.agents.noDevices') }}</li>
          </ul>
        </RouterLink>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.roster > li { border-top: 1px solid var(--border); }
.roster a { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); align-items: center; gap: 10px 24px; padding: 14px 0; }
.roster a:hover strong { color: var(--primary); }
.roster a:focus-visible, .empty:focus-visible { outline: 2px solid var(--ring); outline-offset: 2px; border-radius: 8px; }
.who { min-width: 0; }
strong { display: block; overflow: hidden; font-size: 16px; font-weight: 600; letter-spacing: -.01em; text-overflow: ellipsis; white-space: nowrap; transition: color 160ms; }
small { display: block; overflow: hidden; margin-top: 1px; font-size: 13px; color: var(--muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
.devices { display: flex; flex-wrap: wrap; gap: 6px 18px; min-width: 0; font-size: 13px; }
.devices li { display: inline-flex; align-items: center; gap: 8px; min-width: 0; max-width: 100%; }
.devices li > span:not(.sr-only) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.devices i { flex: none; width: 9px; height: 9px; border: 1.5px solid var(--muted-foreground); border-radius: 50%; }
[data-state="in_session"] i { border-color: var(--success); background: var(--success); box-shadow: 0 0 0 3px color-mix(in oklab, var(--success) 25%, transparent); }
[data-state="reachable"] i { border-color: var(--success); background: var(--success); }
[data-state="offline"], [data-state="unknown"], [data-state="blocked"], .more { color: var(--muted-foreground); }
[data-state="blocked"] { text-decoration: line-through; }
.empty { display: block; padding: 28px 0; border-top: 1px solid var(--border); font-size: 14px; color: var(--muted-foreground); }
@media (max-width: 560px) { .roster a { grid-template-columns: minmax(0, 1fr); } }
</style>
