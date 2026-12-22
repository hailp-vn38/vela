<script setup lang="ts">
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import type { ProviderHealthSnapshot } from '@/api/types/providers'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'
import type { PipelineStage } from './pipeline'
import SignalShape from './SignalShape.vue'

const props = defineProps<{
  stages: PipelineStage[]
  /** False until the provider catalog has been read. */
  known: boolean
  activeSessions: number | null
  health: ProviderHealthSnapshot | null
}>()
const { t, providerTypeLabel } = useI18n()

const talking = computed(() => (props.activeSessions ?? 0) > 0)
const cells = computed(() => props.stages.map((stage) => {
  const entry = Object.values(props.health?.entries ?? {})
    .find(({ provider }) => provider.kind === stage.type && provider.key === stage.lead?.id)
  return {
    ...stage,
    hint: `overview.signal.${stage.type}` as MessageKey,
    to: stage.lead ? `/providers/${encodeURIComponent(stage.lead.id)}` : '/providers',
    latency: entry?.latency_ms ?? null,
  }
}))
</script>

<template>
  <section class="signal studio-panel" aria-labelledby="signal-title" data-testid="overview-signal">
    <header>
      <h2 id="signal-title">{{ t('overview.signal.title') }}</h2>
      <p v-if="activeSessions != null" :data-on="talking">
        <i aria-hidden="true" />{{ talking ? t('overview.signal.talking', { count: activeSessions }) : t('overview.signal.idle') }}
      </p>
    </header>
    <ol :data-talking="talking">
      <li v-for="(cell, index) in cells" :key="cell.type" :style="{ '--step': index }">
        <RouterLink :to="cell.to" :data-stage="cell.type" :data-connected="!known || cell.ready > 0">
          <div class="art"><SignalShape :type="cell.type" :index="index" :count="cells.length" :connected="!known || cell.ready > 0" /></div>
          <div class="copy">
            <h3>{{ providerTypeLabel(cell.type) }}</h3>
            <p>{{ t(cell.hint) }}</p>
            <template v-if="known">
              <strong :title="cell.lead?.name">{{ cell.lead?.name ?? t('overview.signal.none') }}</strong>
              <small>
                <span>{{ t('overview.signal.ready', { ready: cell.ready, total: cell.total }) }}</span>
                <span v-if="cell.latency != null">{{ t('overview.signal.latency', { ms: Math.round(cell.latency) }) }}</span>
              </small>
            </template>
            <div v-else class="card-shimmer mt-3 h-9 rounded-lg bg-surface" />
          </div>
        </RouterLink>
      </li>
    </ol>
  </section>
</template>

<style scoped>
.signal { overflow: hidden; border-radius: 20px; }
header { display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 4px 20px; padding: 22px 26px 0; }
h2 { font-size: 17px; font-weight: 600; letter-spacing: -.015em; }
header p { display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
header i { width: 8px; height: 8px; border-radius: 50%; border: 1.5px solid var(--muted-foreground); }
header [data-on="true"] { color: var(--foreground); }
header [data-on="true"] i { border-color: var(--success); background: var(--success); }

ol { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); }
a { display: flex; flex-direction: column; height: 100%; transition: background 200ms; }
a:hover { background: color-mix(in oklab, var(--studio-violet) 5%, transparent); }
a:focus-visible { outline: 2px solid var(--ring); outline-offset: -3px; border-radius: 18px; }
.art { height: clamp(150px, 15vw, 220px); padding: 22px 0; animation: draw 700ms cubic-bezier(.3, 0, .2, 1) calc(var(--step) * 380ms) both; }
[data-talking="true"] .art { animation: draw 700ms cubic-bezier(.3, 0, .2, 1) calc(var(--step) * 380ms) both, hand-over 4.8s ease-in-out calc(1.6s + var(--step) * 1.2s) infinite; }
.copy { flex: 1; min-width: 0; padding: 2px 26px 24px; }
h3 { font-size: 15px; font-weight: 600; }
.copy p { margin-top: 2px; font-size: 13px; line-height: 1.5; color: var(--muted-foreground); }
strong { display: block; overflow: hidden; margin-top: 14px; font-size: 14px; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
small { display: flex; flex-wrap: wrap; gap: 0 14px; margin-top: 2px; font-size: 13px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
[data-connected="false"] small, [data-connected="false"] strong { color: var(--warning-foreground); }

@keyframes draw { from { clip-path: inset(-20px 100% -20px 0); } to { clip-path: inset(-20px 0 -20px 0); } }
/* While someone talks, attention moves from stage to stage the way a turn does. */
@keyframes hand-over { 0%, 100% { opacity: 1; } 35%, 75% { opacity: .45; } }

@media (max-width: 760px) {
  header { padding: 18px 18px 0; }
  ol { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .art { height: 120px; padding: 16px 0; }
  .copy { padding: 0 18px 20px; }
}
@media (prefers-reduced-motion: reduce) { .art, [data-talking="true"] .art { animation: none; } a { transition: none; } }
</style>
