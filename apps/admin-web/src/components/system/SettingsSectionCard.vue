<script setup lang="ts">
import { Save } from '@lucide/vue'

import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

defineProps<{ id: string; title: string; description: string; live: boolean; dirty: boolean; saving: boolean; error?: string }>()
defineEmits<{ save: []; discard: [] }>()
const { t } = useI18n()
</script>

<template>
  <section class="sys-panel" :data-settings-section="id" :aria-labelledby="`settings-${id}`">
    <header class="sys-panel-header">
      <div>
        <h2 :id="`settings-${id}`">{{ title }}</h2>
        <p>{{ description }}</p>
      </div>
      <span class="settings-when" :data-live="live" :title="t(live ? 'system.settings.liveHint' : 'system.settings.restartHint')">{{ t(live ? 'system.settings.live' : 'system.settings.restart') }}</span>
    </header>
    <form class="assistant-form" @submit.prevent="$emit('save')">
      <p v-if="error" role="alert" class="sys-alert">{{ error }}</p>
      <fieldset class="settings-fields" :disabled="saving"><slot /></fieldset>
      <footer v-show="dirty || saving" class="assistant-form-footer">
        <span class="assistant-save-state" data-dirty="true"><span />{{ t('system.detail.pendingChanges') }}</span>
        <div class="sys-actions">
          <Button type="button" variant="ghost" size="sm" :disabled="saving" @click="$emit('discard')">{{ t('system.detail.discardChanges') }}</Button>
          <Button type="submit" class="sys-primary" :disabled="saving || !dirty"><Save class="size-3.5" aria-hidden="true" />{{ t('common.save') }}</Button>
        </div>
      </footer>
    </form>
  </section>
</template>
