<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  title: string
  value: string
  detail?: string
  state?: string
  percentage?: number | null
}>()
const gauge = computed(() => props.percentage != null && Number.isFinite(props.percentage)
  ? Math.min(100, Math.max(0, props.percentage)) : null)
const level = computed(() => gauge.value == null ? undefined : gauge.value >= 90 ? 'high' : gauge.value >= 75 ? 'raised' : 'normal')
</script>

<template>
  <article class="vital" :data-level="level">
    <header><h3>{{ title }}</h3><span v-if="state" role="status">{{ state }}</span></header>
    <p class="vital-value">{{ value }}</p>
    <div v-if="gauge !== null" role="progressbar" :aria-label="title" :aria-valuenow="gauge" :aria-valuemin="0" :aria-valuemax="100" class="vital-gauge">
      <div :style="{ width: `${gauge}%` }" />
    </div>
    <p v-if="detail" class="vital-detail">{{ detail }}</p>
  </article>
</template>

<style scoped>
.vital { display: flex; flex-direction: column; height: 100%; min-width: 0; padding: 18px 20px; }
.vital header { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
.vital h3 { font-size: 13px; font-weight: 500; color: var(--muted-foreground); }
.vital header span { font-size: 12px; color: var(--warning-foreground); }
.vital-value { margin-top: 6px; font-size: 30px; font-weight: 600; line-height: 1.2; letter-spacing: -.03em; font-variant-numeric: tabular-nums; }
.vital-gauge { height: 6px; margin-top: 12px; overflow: hidden; border-radius: 3px; background: var(--muted); }
.vital-gauge > div { height: 100%; border-radius: 3px; background: var(--primary); transition: width 600ms ease-out; }
.vital[data-level="raised"] .vital-gauge > div { background: var(--warning); }
.vital[data-level="high"] .vital-gauge > div { background: var(--danger); }
.vital-detail { margin-top: auto; padding-top: 10px; font-size: 12px; line-height: 1.5; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
@media (prefers-reduced-motion: reduce) { .vital-gauge > div { transition: none; } }
</style>
