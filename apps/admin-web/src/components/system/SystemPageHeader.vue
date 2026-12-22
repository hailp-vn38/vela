<script setup lang="ts">
import { ArrowLeft } from '@lucide/vue'
import { useRouter } from 'vue-router'

import { useI18n } from '@/composables/useI18n'
import SystemNav from './SystemNav.vue'
import type { SystemPage } from './system-pages'

defineProps<{ page: SystemPage; title: string; description: string }>()
const router = useRouter()
const { t } = useI18n()
</script>

<template>
  <header class="sys-page-header" data-detail-header>
    <div class="sys-title-row">
      <button v-if="page !== 'overview'" type="button" class="sys-back" data-detail-back
        :aria-label="t('system.detail.back')" :title="t('system.detail.back')" @click="router.push({ name: 'system' })">
        <ArrowLeft class="size-4" aria-hidden="true" />
      </button>
      <div class="sys-title">
        <h1>{{ title }}</h1>
        <p class="sys-page-description">{{ description }}</p>
      </div>
      <div v-if="$slots.actions" class="sys-actions sys-header-actions"><slot name="actions" /></div>
    </div>
    <SystemNav :current="page" />
  </header>
</template>

<style src="../../styles/shared/system-detail.css"></style>
