<script setup lang="ts">
import { Check, Copy } from '@lucide/vue'
import { onBeforeUnmount, ref } from 'vue'

import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { notify } from '@/composables/useNotify'

const props = defineProps<{ value: string; label?: string }>()

const { t } = useI18n()
const copied = ref(false)
let resetTimer: ReturnType<typeof setTimeout> | undefined

async function copy() {
  try {
    await navigator.clipboard.writeText(props.value)
  } catch {
    notify.warning(t('inferenceApi.copyFailed'))
    return
  }
  copied.value = true
  clearTimeout(resetTimer)
  resetTimer = setTimeout(() => {
    copied.value = false
  }, 1500)
}

onBeforeUnmount(() => clearTimeout(resetTimer))
</script>

<template>
  <Button variant="outline" size="sm" class="h-7 shrink-0 gap-1.5 px-2 text-xs" :aria-label="label ?? t('inferenceApi.copy')" @click="copy">
    <Check v-if="copied" class="size-3.5" aria-hidden="true" />
    <Copy v-else class="size-3.5" aria-hidden="true" />
    <span>{{ copied ? t('inferenceApi.copied') : t('inferenceApi.copy') }}</span>
  </Button>
</template>
