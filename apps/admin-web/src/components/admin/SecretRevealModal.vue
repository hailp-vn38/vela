<script setup lang="ts">
import { Check, Copy, ShieldAlert } from '@lucide/vue'
import { computed, onBeforeUnmount, ref, watch } from 'vue'

import BaseModal from '@/components/admin/BaseModal.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

const props = withDefaults(
  defineProps<{
    open: boolean
    title: string
    secret: string
    description?: string
  }>(),
  { description: '' },
)

const emit = defineEmits<{ close: [] }>()

const { t } = useI18n()

const acknowledged = ref(false)
const copied = ref(false)
const showShortcut = ref(false)
const secretInput = ref<HTMLInputElement>()
let resetTimer: ReturnType<typeof setTimeout> | undefined

// Esc, backdrop and the close button all route through this setter; it only fires once the user has ticked.
const isOpen = computed({
  get: () => props.open,
  set: (value: boolean) => {
    if (!value) emit('close')
  },
})

watch(
  () => props.open,
  (value) => {
    if (value) {
      acknowledged.value = false
      copied.value = false
      showShortcut.value = false
    }
  },
)

function selectSecret() {
  secretInput.value?.select()
}

async function copy() {
  if (!navigator.clipboard?.writeText) {
    selectSecret()
    showShortcut.value = true
    return
  }
  try {
    await navigator.clipboard.writeText(props.secret)
  } catch {
    selectSecret()
    showShortcut.value = true
    return
  }
  copied.value = true
  clearTimeout(resetTimer)
  resetTimer = setTimeout(() => {
    copied.value = false
  }, 2000)
}

onBeforeUnmount(() => clearTimeout(resetTimer))
</script>

<template>
  <BaseModal
    v-model="isOpen"
    :title="title"
    :description="description"
    :close-disabled="!acknowledged"
    width-class="max-w-lg"
    data-testid="secret-reveal-modal"
  >
    <div class="space-y-4">
      <div class="flex gap-2.5 rounded-xl border border-warning/40 bg-warning/10 p-3">
        <ShieldAlert class="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
        <p class="text-sm text-foreground">{{ t('inferenceApi.reveal.warning') }}</p>
      </div>

      <div class="space-y-2">
        <p class="text-xs font-semibold text-muted-foreground">{{ t('inferenceApi.reveal.secretLabel') }}</p>
        <input
          ref="secretInput"
          :value="secret"
          readonly
          data-secret-input
          :aria-label="t('inferenceApi.reveal.secretLabel')"
          class="w-full select-all rounded-lg border border-border bg-surface px-3 py-3 font-mono text-base text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
          @click="selectSecret"
        />
        <Button class="h-11 w-full gap-2" data-action="copy-secret" @click="copy">
          <Check v-if="copied" class="size-4" aria-hidden="true" />
          <Copy v-else class="size-4" aria-hidden="true" />
          {{ copied ? t('inferenceApi.reveal.copied') : t('inferenceApi.copy') }}
        </Button>
        <p v-if="showShortcut" data-copy-hint class="text-xs text-muted-foreground">{{ t('inferenceApi.reveal.shortcut') }}</p>
      </div>

      <div class="space-y-1.5">
        <p class="text-xs text-muted-foreground">{{ t('inferenceApi.reveal.envNote') }}</p>
        <code class="block rounded-md border border-border/70 bg-surface px-3 py-2 font-mono text-xs text-foreground">export INFERENCE_API_KEY=…</code>
      </div>

      <label class="flex cursor-pointer items-center gap-2.5 text-sm text-foreground">
        <input v-model="acknowledged" type="checkbox" data-acknowledge class="size-4 accent-[var(--studio-violet)]" />
        {{ t('inferenceApi.reveal.acknowledge') }}
      </label>
    </div>

    <template #footer>
      <div class="flex justify-end">
        <Button :disabled="!acknowledged" data-action="done" @click="emit('close')">{{ t('inferenceApi.reveal.done') }}</Button>
      </div>
    </template>
  </BaseModal>
</template>
