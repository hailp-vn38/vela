<script setup lang="ts">
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import { useI18n } from '@/composables/useI18n'

import InferenceApiTabs from './InferenceApiTabs.vue'

const { t } = useI18n()
</script>

<template>
  <section class="space-y-4" data-testid="inference-api-usage-page">
    <DirectoryHero tone="inference" :eyebrow="t('inferenceApi.eyebrow')" :title="t('inferenceApi.title')" :intro="t('inferenceApi.intro')" :stats="[]" />
    <InferenceApiTabs />
    <div class="studio-panel p-6 text-center">
      <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.placeholder.title') }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ t('inferenceApi.placeholder.desc') }}</p>
    </div>
  </section>
</template>
