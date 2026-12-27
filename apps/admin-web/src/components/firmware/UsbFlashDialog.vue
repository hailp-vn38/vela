<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { onBeforeRouteLeave } from 'vue-router'

import { formatApiError } from '@/api/errors'
import { firmwareApi } from '@/api/firmware'
import type { FirmwareRelease } from '@/api/types/firmware'
import BaseModal from '@/components/admin/BaseModal.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { flashOverUsb, usbFlashSupported, UsbFlashError } from '@/lib/usbFlash'

const props = defineProps<{ release?: FirmwareRelease }>()
const open = defineModel<boolean>({ required: true })
const { t } = useI18n()

const supported = usbFlashSupported()
const eraseSettings = ref(false)
const step = ref<'idle' | 'download' | 'connect' | 'write' | 'done'>('idle')
const percent = ref(0)
const error = ref('')
const busy = computed(() => step.value !== 'idle' && step.value !== 'done')

watch(open, () => { step.value = 'idle'; error.value = ''; eraseSettings.value = false })

// Leaving now would cut the write short.
const holdPage = (event: BeforeUnloadEvent) => { event.preventDefault() }
watch(busy, value => { if (value) addEventListener('beforeunload', holdPage); else removeEventListener('beforeunload', holdPage) })
onBeforeUnmount(() => removeEventListener('beforeunload', holdPage))
onBeforeRouteLeave(() => !busy.value)

async function flash() {
  const release = props.release
  if (!release || busy.value) return
  error.value = ''
  let port: SerialPort
  try {
    // The port picker needs the click itself, so it comes before the download.
    port = await navigator.serial.requestPort()
  } catch (cause) {
    if (!(cause instanceof DOMException && cause.name === 'NotFoundError')) error.value = t('firmware.usb.failed')
    return
  }
  try {
    step.value = 'download'
    const image = new Uint8Array(await (await firmwareApi.file(release.id, 'full')).arrayBuffer())
    percent.value = 0
    step.value = 'connect'
    await flashOverUsb(port, image, {
      chipId: release.chip_id,
      keepSettings: !eraseSettings.value,
      onProgress(fraction) {
        step.value = 'write'
        percent.value = Math.floor(fraction * 100)
      },
    })
    step.value = 'done'
  } catch (cause) {
    const reason = step.value
    step.value = 'idle'
    error.value = cause instanceof UsbFlashError ? t(`firmware.usb.${cause.code}`)
      : reason === 'download' ? formatApiError(cause)
        : t(reason === 'connect' ? 'firmware.usb.connectFailed' : 'firmware.usb.failed')
  }
}
</script>

<template>
  <BaseModal v-model="open" :title="t('firmware.usb.title', { version: release?.version ?? '' })" :description="t('firmware.usb.description', { board: release?.board_name ?? '' })" :close-disabled="busy" width-class="max-w-lg">
    <p v-if="!supported" class="text-sm text-muted-foreground" data-usb-unsupported>{{ t('firmware.usb.unsupported') }}</p>
    <div v-else class="space-y-4 text-sm">
      <label class="flex items-start gap-3">
        <input v-model="eraseSettings" type="checkbox" class="mt-1" :disabled="busy" />
        <span><strong class="block font-medium">{{ t('firmware.usb.erase') }}</strong><span class="text-xs text-muted-foreground">{{ t('firmware.usb.eraseHint') }}</span></span>
      </label>
      <div v-if="step !== 'idle'" role="status">
        <p>{{ t(`firmware.usb.step.${step}`, { percent }) }}</p>
        <progress v-if="step === 'write'" class="mt-2 w-full" max="100" :value="percent" />
      </div>
    </div>
    <p v-if="error" role="alert" class="mt-3 text-sm text-danger-foreground">{{ error }}</p>
    <template #footer>
      <div class="flex justify-end gap-2">
        <Button variant="outline" :disabled="busy" @click="open = false">{{ t('common.close') }}</Button>
        <Button v-if="supported" data-usb-flash :disabled="busy" @click="flash">{{ t('firmware.usb.action') }}</Button>
      </div>
    </template>
  </BaseModal>
</template>
