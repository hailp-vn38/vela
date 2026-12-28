<script setup lang="ts">
import { onBeforeUnmount, onMounted, computed, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import { firmwareApi } from '@/api/firmware'
import type { DeviceFirmware, FirmwareRelease } from '@/api/types/firmware'
import { isUpdating, matchesBoard, shortBuild, updateErrorKey, updateStatus } from '@/components/firmware/presentation'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

const props = defineProps<{ deviceId: string }>()
const { t, formatDateTime } = useI18n()
const device = ref<DeviceFirmware>()
const releases = ref<FirmwareRelease[]>([])
const chosen = ref('')
const saving = ref(false)
const error = ref('')
let timer: ReturnType<typeof setInterval> | undefined
const controller = new AbortController()

const choices = computed(() => device.value
  ? releases.value.filter(release => matchesBoard(device.value!, release) && release.build_id !== device.value!.build_id)
  : [])
const status = computed(() => device.value && updateStatus(device.value))
const failure = computed(() => device.value && updateErrorKey(device.value))
const target = computed(() => releases.value.find(release => release.id === device.value?.release_id))

async function run(action: () => Promise<DeviceFirmware>) {
  if (saving.value) return
  saving.value = true
  error.value = ''
  try {
    device.value = await action()
    chosen.value = ''
  } catch (cause) {
    error.value = formatApiError(cause)
  } finally {
    saving.value = false
  }
}

async function refresh() {
  if (saving.value || !device.value || !isUpdating(device.value)) return
  try {
    const latest = await firmwareApi.device(props.deviceId, controller.signal)
    if (!saving.value) device.value = latest
  } catch {
    // The next tick asks again.
  }
}

onMounted(async () => {
  timer = setInterval(() => { void refresh() }, 5000)
  try {
    [device.value, releases.value] = await Promise.all([
      firmwareApi.device(props.deviceId, controller.signal),
      firmwareApi.releases(controller.signal),
    ])
  } catch (cause) {
    if (!controller.signal.aborted) error.value = formatApiError(cause)
  }
})
onBeforeUnmount(() => {
  clearInterval(timer)
  controller.abort()
})
</script>

<template>
  <section class="studio-panel" data-device-firmware>
    <div class="flex items-center justify-between gap-3">
      <h2 class="font-semibold">{{ t('firmware.title') }}</h2>
      <RouterLink :to="{ name: 'firmware' }" class="text-xs text-muted-foreground hover:underline">{{ t('firmware.manage') }}</RouterLink>
    </div>
    <template v-if="device">
      <p v-if="!device.reported_at" class="mt-3 text-sm text-muted-foreground">{{ t('firmware.neverReported') }}</p>
      <template v-else>
        <dl class="mt-4 grid gap-4 text-sm sm:grid-cols-2">
          <div><dt class="text-xs text-muted-foreground">{{ t('firmware.current') }}</dt><dd class="mt-1 font-medium">{{ device.version }}<small v-if="device.build_id" class="block font-normal text-muted-foreground">{{ shortBuild(device.build_id) }}</small></dd></div>
          <div class="min-w-0"><dt class="text-xs text-muted-foreground">{{ t('firmware.board') }}</dt><dd class="mt-1 break-words font-medium">{{ device.board_name ?? t('common.unknown') }}</dd></div>
          <div class="sm:col-span-2"><dt class="text-xs text-muted-foreground">{{ t('firmware.reported') }}</dt><dd class="mt-1">{{ formatDateTime(new Date(device.reported_at * 1000)) }}</dd></div>
        </dl>
        <div v-if="status" class="mt-4 rounded-lg border border-border p-3 text-sm" :role="device.state === 'failed' ? 'alert' : 'status'" :data-firmware-state="device.state">
          <p class="font-medium">{{ t(status.key, status.params) }}<template v-if="target"> · {{ target.version }}</template></p>
          <p v-if="failure" class="mt-1 text-danger-foreground">{{ t(failure) }}</p>
          <div v-if="device.state !== 'done'" class="mt-3 flex gap-2">
            <Button v-if="device.state === 'failed' && target" size="sm" :disabled="saving" data-firmware-retry @click="run(() => firmwareApi.install(deviceId, target!.id))">{{ t('firmware.retry') }}</Button>
            <Button size="sm" variant="outline" :disabled="saving" data-firmware-cancel @click="run(() => firmwareApi.cancel(deviceId))">{{ t('firmware.cancel') }}</Button>
          </div>
        </div>
        <template v-if="!isUpdating(device)">
          <p v-if="!device.updatable" class="mt-4 text-sm text-muted-foreground">{{ t('firmware.notUpdatable') }}</p>
          <p v-else-if="!choices.length" class="mt-4 text-sm text-muted-foreground">{{ t('firmware.noMatch') }}</p>
          <form v-else class="mt-4 flex gap-2" @submit.prevent="run(() => firmwareApi.install(deviceId, chosen))">
            <select v-model="chosen" class="admin-input min-w-0 flex-1" :aria-label="t('firmware.choose')" :disabled="saving">
              <option value="">{{ t('firmware.choose') }}</option>
              <option v-for="release in choices" :key="release.id" :value="release.id">{{ release.version }} · {{ shortBuild(release.build_id) }}</option>
            </select>
            <Button type="submit" :disabled="saving || !chosen">{{ t('firmware.installAction') }}</Button>
          </form>
        </template>
      </template>
    </template>
    <p v-if="error" role="alert" class="mt-3 text-sm text-danger-foreground">{{ error }}</p>
  </section>
</template>
