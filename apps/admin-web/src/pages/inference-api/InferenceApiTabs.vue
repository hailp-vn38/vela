<script setup lang="ts">
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()

const sections = [
  { name: 'inference-api', label: 'inferenceApi.tabs.overview' },
  { name: 'inference-api-reference', label: 'inferenceApi.tabs.reference' },
  { name: 'inference-api-keys', label: 'inferenceApi.tabs.keys' },
  { name: 'inference-api-usage', label: 'inferenceApi.tabs.usage' },
] as const
</script>

<template>
  <nav
    class="flex gap-1 overflow-x-auto border-b border-border/70"
    :aria-label="t('inferenceApi.tabs.label')"
    data-testid="inference-api-tabs"
  >
    <router-link
      v-for="section in sections"
      :key="section.name"
      :to="{ name: section.name }"
      exact-active-class="inference-tab-active"
      class="-mb-px whitespace-nowrap border-b-2 border-transparent px-3 py-2 text-sm font-medium text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
    >
      {{ t(section.label) }}
    </router-link>
  </nav>
</template>

<style scoped>
.inference-tab-active {
  border-color: var(--studio-violet);
  color: var(--foreground);
}
</style>
