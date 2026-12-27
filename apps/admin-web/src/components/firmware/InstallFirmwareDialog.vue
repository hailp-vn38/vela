<script setup lang="ts">
import { computed, ref, watch } from 'vue'

import { formatApiError } from '@/api/errors'
import { firmwareApi } from '@/api/firmware'
import type { DeviceFirmware, FirmwareRelease } from '@/api/types/firmware'
import BaseModal from '@/components/admin/BaseModal.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { matchesBoard, updateStatus } from './presentation'

const props = defineProps<{ release?: FirmwareRelease; devices: DeviceFirmware[] }>()
const open = defineModel<boolean>({ required: true })
const emit = defineEmits<{ installed: [] }>()
const { t } = useI18n()

const selected = ref<string[]>([])
const saving = ref(false)
const error = ref('')

const rows = computed(() => props.devices
  .filter(device => props.release && matchesBoard(device, props.release))
  .map((device) => {
    const status = updateStatus(device)
    const running = device.build_id === props.release!.build_id
    return {
      device,
      blocked: running || !device.updatable,
      note: running ? t('firmware.alreadyRunning')
        : !device.updatable ? t('firmware.notUpdatable')
          : status && device.state !== 'done' ? t(status.key, status.params) : '',
    }
  }))

watch(open, () => { selected.value = []; error.value = '' })

async function install() {
  if (!props.release || saving.value) return
  saving.value = true
  error.value = ''
  try {
    for (const deviceId of [...selected.value]) {
      await firmwareApi.install(deviceId, props.release.id)
      selected.value = selected.value.filter(id => id !== deviceId)
    }
    open.value = false
  } catch (cause) {
    error.value = formatApiError(cause)
  } finally {
    saving.value = false
    emit('installed')
  }
}
</script>

<template>
  <BaseModal v-model="open" :title="t('firmware.installTitle', { version: release?.version ?? '' })" :description="t('firmware.installHint')" :close-disabled="saving" width-class="max-w-lg">
    <p v-if="!rows.length" class="text-sm text-muted-foreground">{{ t('firmware.noDevices', { board: release?.board_name ?? '' }) }}</p>
    <ul v-else class="divide-y divide-border">
      <li v-for="{ device, blocked, note } in rows" :key="device.device_id">
        <label class="flex items-center gap-3 py-3 text-sm" :class="blocked ? 'opacity-60' : 'cursor-pointer'">
          <input v-model="selected" type="checkbox" :value="device.device_id" :disabled="blocked || saving" data-firmware-device />
          <span class="min-w-0 flex-1">
            <strong class="block truncate font-medium">{{ device.name || device.device_id }}</strong>
            <span class="text-xs text-muted-foreground">{{ device.version }}<template v-if="note"> · {{ note }}</template></span>
          </span>
        </label>
      </li>
    </ul>
    <p v-if="error" role="alert" class="mt-3 text-sm text-danger-foreground">{{ error }}</p>
    <template #footer>
      <div class="flex justify-end gap-2">
        <Button variant="outline" :disabled="saving" @click="open = false">{{ t('common.cancel') }}</Button>
        <Button data-firmware-install :disabled="saving || !selected.length" @click="install">{{ saving ? t('common.loading') : t('firmware.installAction') }}</Button>
      </div>
    </template>
  </BaseModal>
</template>
