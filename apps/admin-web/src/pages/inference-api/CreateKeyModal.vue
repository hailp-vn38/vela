<script setup lang="ts">
import { computed, ref, watch } from 'vue'

import { formatApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { CreatedInferenceApiKey } from '@/api/types/inference-api'
import BaseModal from '@/components/admin/BaseModal.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { notify } from '@/composables/useNotify'

import { KEY_NAME_MAX_LENGTH, isValidKeyName } from './inferenceApiUi'

// Vue has no autofocus for elements inserted after mount; the name input focuses itself.
const vFocus = { mounted: (el: HTMLElement) => el.focus() }

const open = defineModel<boolean>({ required: true })
const emit = defineEmits<{ created: [created: CreatedInferenceApiKey] }>()

const { t } = useI18n()

const name = ref('')
const creating = ref(false)
const valid = computed(() => isValidKeyName(name.value))

watch(open, (value) => {
  if (value) name.value = ''
})

async function submit() {
  if (!valid.value || creating.value) return
  creating.value = true
  try {
    const res = await inferenceApi.createKey({ name: name.value.trim() })
    open.value = false
    emit('created', res)
    notify.success(t('inferenceApi.keys.create.success'))
  } catch (cause) {
    notify.error(formatApiError(cause))
  } finally {
    creating.value = false
  }
}
</script>

<template>
  <BaseModal
    v-model="open"
    :title="t('inferenceApi.keys.create.title')"
    :description="t('inferenceApi.keys.nameHint')"
    width-class="max-w-md"
    data-testid="create-key-modal"
  >
    <form id="create-key-form" class="space-y-1.5" @submit.prevent="submit">
      <label class="block space-y-1.5">
        <span class="text-xs font-semibold text-muted-foreground">{{ t('inferenceApi.keys.create.nameLabel') }}</span>
        <input
          v-model="name"
          v-focus
          data-input="key-name"
          class="admin-input text-sm"
          :placeholder="t('inferenceApi.keys.create.placeholder')"
          :aria-invalid="name !== '' && !valid"
        />
      </label>
      <p data-name-counter class="text-right font-mono text-[11px]" :class="valid || name === '' ? 'text-muted-foreground' : 'text-danger'">
        {{ name.length }}/{{ KEY_NAME_MAX_LENGTH }}
      </p>
    </form>
    <template #footer>
      <div class="flex justify-end gap-2">
        <Button variant="outline" @click="open = false">{{ t('common.cancel') }}</Button>
        <Button type="submit" form="create-key-form" data-action="submit-create" :disabled="!valid || creating">
          {{ t('inferenceApi.keys.create.submit') }}
        </Button>
      </div>
    </template>
  </BaseModal>
</template>
