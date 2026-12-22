<script setup lang="ts">
import { computed, ref } from 'vue'

import { useI18n } from '@/composables/useI18n'
import { formatPercent } from '@/lib/system-metrics'

/** Host CPU samples kept by this browser tab, oldest first. The newest sits on the right edge. */
const props = defineProps<{ values: readonly number[]; intervalMs: number; compact?: boolean }>()
const { t } = useI18n()

const SLOTS = 60
const hovered = ref<number | null>(null)

const points = computed(() => props.values.slice(-SLOTS).map((value, index, all) => ({
  value,
  x: ((SLOTS - all.length + index) / (SLOTS - 1)) * 100,
  y: 100 - Math.min(100, Math.max(0, value)),
  secondsAgo: Math.round(((all.length - 1 - index) * props.intervalMs) / 1000),
})))
const line = computed(() => points.value.map(({ x, y }, i) => `${i ? 'L' : 'M'}${x.toFixed(2)} ${y.toFixed(2)}`).join(''))
const area = computed(() => points.value.length ? `${line.value}L100 100L${points.value[0]!.x.toFixed(2)} 100Z` : '')
const last = computed(() => points.value.at(-1))
const active = computed(() => hovered.value == null ? undefined : points.value[hovered.value])
const windowMinutes = computed(() => Math.round((SLOTS * props.intervalMs) / 60_000))
const label = computed(() => t('system.trace.label', { value: formatPercent(last.value?.value) }))

function onMove(event: PointerEvent) {
  const box = (event.currentTarget as HTMLElement).getBoundingClientRect()
  if (props.compact || !box.width || !points.value.length) return
  const slot = Math.round(((event.clientX - box.left) / box.width) * (SLOTS - 1))
  hovered.value = Math.min(points.value.length - 1, Math.max(0, slot - (SLOTS - points.value.length)))
}
</script>

<template>
  <div class="trace" :data-compact="compact || undefined">
    <div class="trace-plot" role="img" :aria-label="label" @pointermove="onMove" @pointerleave="hovered = null">
      <template v-if="!compact">
        <span v-for="tick in [100, 50, 0]" :key="tick" class="trace-grid" :style="{ top: `${100 - tick}%` }"><i>{{ tick }}%</i></span>
      </template>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        <template v-if="points.length > 1">
          <path :d="area" class="trace-area" /><path :d="line" class="trace-line" />
        </template>
      </svg>
      <p v-if="points.length < 2" class="trace-empty">{{ t('system.trace.waiting') }}</p>
      <span v-else-if="last && !active" class="trace-dot" :style="{ left: `${last.x}%`, top: `${last.y}%` }" />
      <template v-if="active">
        <span class="trace-cursor" :style="{ left: `${active.x}%` }" />
        <span class="trace-dot" :style="{ left: `${active.x}%`, top: `${active.y}%` }" />
        <span class="trace-tip" :data-flip="active.x > 75 || undefined" :style="{ left: `${active.x}%` }">
          <strong>{{ formatPercent(active.value) }}</strong>{{ active.secondsAgo ? t('system.trace.ago', { seconds: active.secondsAgo }) : t('system.trace.now') }}
        </span>
      </template>
    </div>
    <div v-if="!compact" class="trace-axis" aria-hidden="true"><span>{{ t('system.trace.window', { minutes: windowMinutes }) }}</span><span>{{ t('system.trace.now') }}</span></div>
  </div>
</template>

<style scoped>
.trace-plot { position: relative; height: 220px; touch-action: pan-y; }
.trace[data-compact] .trace-plot { height: 28px; }
.trace:not([data-compact]) { padding-left: 42px; }
.trace svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
.trace-line { fill: none; stroke: var(--primary); stroke-width: 2; stroke-linejoin: round; stroke-linecap: round; vector-effect: non-scaling-stroke; }
.trace-area { fill: color-mix(in oklab, var(--primary) 12%, transparent); }
.trace-grid { position: absolute; left: 0; right: 0; height: 1px; background: var(--border); }
.trace-grid i { position: absolute; right: calc(100% + 10px); top: -.65em; font: 12px/1.3 inherit; font-style: normal; font-size: 12px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
.trace-dot { position: absolute; width: 10px; height: 10px; margin: -5px; border: 2px solid var(--card); border-radius: 50%; background: var(--primary); pointer-events: none; }
.trace-cursor { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--muted-foreground); opacity: .5; pointer-events: none; }
.trace-tip { position: absolute; top: 0; display: flex; gap: 8px; margin-left: 10px; padding: 6px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--surface-elevated); box-shadow: 0 4px 12px rgb(0 0 0 / .1); color: var(--muted-foreground); font-size: 12px; white-space: nowrap; pointer-events: none; }
.trace-tip[data-flip] { transform: translateX(calc(-100% - 20px)); }
.trace-tip strong { color: var(--foreground); font-variant-numeric: tabular-nums; }
.trace-empty { position: absolute; inset: 0; display: grid; place-items: center; font-size: 12px; color: var(--muted-foreground); }
.trace-axis { display: flex; justify-content: space-between; margin-top: 10px; font-size: 12px; color: var(--muted-foreground); }
</style>
