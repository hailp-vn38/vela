<script setup lang="ts">
import { computed } from 'vue'

import { useI18n } from '@/composables/useI18n'
import { formatBytes } from '@/lib/system-metrics'

/** How one resource is divided; `parts` is empty when the reading is unavailable. */
const props = defineProps<{
  title: string
  value: string
  total: string
  parts: { label: string; bytes: number; tone: 'strong' | 'soft' | 'empty' }[]
}>()
const { t } = useI18n()
const label = computed(() => `${props.title}: ${props.parts.map(part => `${part.label} ${formatBytes(part.bytes)}`).join(', ')}`)
</script>

<template>
  <section class="sys-panel usage" :aria-label="title">
    <header><div><h2>{{ title }}</h2><strong>{{ value }}</strong></div><span>{{ total }}</span></header>
    <template v-if="parts.length">
      <div class="usage-bar" role="img" :aria-label="label">
        <span v-for="part in parts" :key="part.label" :data-tone="part.tone" :title="`${part.label}: ${formatBytes(part.bytes)}`" :style="{ flexGrow: part.bytes }" />
      </div>
      <ul><li v-for="part in parts" :key="part.label"><i :data-tone="part.tone" aria-hidden="true" />{{ part.label }}<b>{{ formatBytes(part.bytes) }}</b></li></ul>
    </template>
    <p v-else>{{ t('system.unavailable') }}</p>
  </section>
</template>

<style scoped>
.usage { padding: 22px 24px; }
.usage header { display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; }
.usage h2 { font-size: 14px; font-weight: 500; color: var(--muted-foreground); }
.usage strong { display: block; margin-top: 2px; font-size: 30px; font-weight: 600; line-height: 1.2; letter-spacing: -.03em; font-variant-numeric: tabular-nums; }
.usage header > span, .usage > p { padding-bottom: 4px; font-size: 13px; color: var(--muted-foreground); font-variant-numeric: tabular-nums; }
.usage-bar { display: flex; gap: 2px; height: 20px; margin-top: 16px; }
.usage-bar span { flex-basis: 0; min-width: 3px; }
.usage-bar span:first-child { border-radius: 5px 0 0 5px; }
.usage-bar span:last-child { border-radius: 0 5px 5px 0; }
[data-tone="strong"] { background: var(--primary); }
[data-tone="soft"] { background: color-mix(in oklab, var(--primary) 38%, var(--card)); }
[data-tone="empty"] { background: var(--muted); }
.usage ul { display: flex; flex-wrap: wrap; gap: 8px 24px; margin-top: 14px; font-size: 13px; color: var(--muted-foreground); }
.usage li { display: inline-flex; align-items: center; gap: 8px; }
.usage i { width: 10px; height: 10px; border-radius: 3px; }
.usage i[data-tone="empty"] { box-shadow: inset 0 0 0 1px var(--border); }
.usage b { font-weight: 500; color: var(--foreground); font-variant-numeric: tabular-nums; }
</style>
