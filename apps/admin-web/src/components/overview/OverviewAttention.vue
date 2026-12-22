<script setup lang="ts">
import { ArrowRight, CircleAlert, Info, TriangleAlert } from '@lucide/vue'
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { useI18n } from '@/composables/useI18n'
import type { AttentionItem } from './useAttention'

const props = defineProps<{ items: AttentionItem[] }>()
const { t } = useI18n()

const LIMIT = 4
const expanded = ref(false)
const visible = computed(() => expanded.value ? props.items : props.items.slice(0, LIMIT))
const icons = { bad: CircleAlert, warn: TriangleAlert, info: Info }
</script>

<template>
  <section aria-labelledby="attention-title" data-testid="overview-attention">
    <h2 id="attention-title">{{ t('overview.attention.title') }}</h2>
    <ul>
      <li v-for="item in visible" :key="item.id">
        <RouterLink :to="item.to" :data-tone="item.tone">
          <component :is="icons[item.tone]" class="mark" aria-hidden="true" />
          <span>{{ item.text }}</span>
          <ArrowRight class="arrow" aria-hidden="true" />
        </RouterLink>
      </li>
    </ul>
    <button v-if="!expanded && items.length > LIMIT" type="button" @click="expanded = true">
      {{ t('overview.attention.more', { count: items.length - LIMIT }) }}
    </button>
  </section>
</template>

<style scoped>
h2 { margin-bottom: 6px; font-size: 13px; font-weight: 500; color: var(--muted-foreground); }
li + li { border-top: 1px solid var(--border); }
a { display: grid; grid-template-columns: 18px minmax(0, 1fr) 16px; align-items: center; gap: 12px; padding: 10px 0; font-size: 14px; line-height: 1.45; }
a span { overflow-wrap: anywhere; }
.mark { width: 18px; height: 18px; color: var(--muted-foreground); }
[data-tone="bad"] .mark { color: var(--danger); }
[data-tone="warn"] .mark { color: var(--warning); }
.arrow { width: 16px; height: 16px; color: var(--muted-foreground); transition: transform 160ms; }
a:hover span { text-decoration: underline; text-underline-offset: 3px; }
a:hover .arrow { transform: translateX(3px); }
button { padding: 8px 0 8px 30px; font-size: 13px; font-weight: 500; color: var(--primary); cursor: pointer; }
button:hover { text-decoration: underline; text-underline-offset: 3px; }
a:focus-visible, button:focus-visible { outline: 2px solid var(--ring); outline-offset: 2px; border-radius: 6px; }
@media (prefers-reduced-motion: reduce) { .arrow { transition: none; } }
</style>
