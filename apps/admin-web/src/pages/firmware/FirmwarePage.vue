<script setup lang="ts">
import { AlertTriangle, Cpu, Download, FileUp, HardDriveUpload, Package, RefreshCw, Trash2, Usb } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import { firmwareApi } from '@/api/firmware'
import type { DeviceFirmware, FirmwareArtifactKind, FirmwareRelease } from '@/api/types/firmware'
import CardListSkeleton from '@/components/admin/CardListSkeleton.vue'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import InstallFirmwareDialog from '@/components/firmware/InstallFirmwareDialog.vue'
import UsbFlashDialog from '@/components/firmware/UsbFlashDialog.vue'
import { isUpdating, shortBuild } from '@/components/firmware/presentation'
import { uploadRelease } from '@/components/firmware/upload'
import { ActionMenu, MenuItem } from '@/components/ui/action-menu'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { useErrorToast } from '@/composables/useNotify'

const { t, formatDateTime } = useI18n()
const releases = ref<FirmwareRelease[]>([])
const devices = ref<DeviceFirmware[]>([])
const loading = ref(true)
const error = ref('')
useErrorToast(() => error.value, { retry: () => load() })

const dragging = ref(false)
const progress = ref('')
const uploadError = ref('')
const uploaded = ref('')

const installOpen = ref(false)
const usbOpen = ref(false)
const deleteOpen = ref(false)
const target = ref<FirmwareRelease>()

let activeRequest: AbortController | undefined
let timer: ReturnType<typeof setInterval> | undefined

const updating = computed(() => devices.value.filter(isUpdating))
const heroStats = computed(() => [
  { label: t('firmware.releases'), value: releases.value.length, icon: Package },
  { label: t('firmware.updating'), value: updating.value.length, icon: RefreshCw },
  { label: t('firmware.failedCount'), value: devices.value.filter(device => device.state === 'failed').length, icon: AlertTriangle },
])
const boards = computed(() => {
  const groups = new Map<string, FirmwareRelease[]>()
  for (const release of releases.value) {
    groups.set(release.board_name, [...groups.get(release.board_name) ?? [], release])
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b))
})

async function load() {
  activeRequest?.abort()
  const controller = new AbortController()
  activeRequest = controller
  error.value = ''
  try {
    const [releaseList, deviceList] = await Promise.all([
      firmwareApi.releases(controller.signal),
      firmwareApi.devices(controller.signal),
    ])
    if (controller.signal.aborted) return
    releases.value = releaseList
    devices.value = deviceList
  } catch (cause) {
    if (!controller.signal.aborted) error.value = formatApiError(cause)
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

async function upload(files: File[]) {
  if (!files.length || progress.value) return
  uploadError.value = ''
  uploaded.value = ''
  try {
    const release = await uploadRelease(files, (file, index, total) => {
      progress.value = t('firmware.uploading', { file, index, total })
    })
    uploaded.value = t('firmware.uploaded', { version: release.version, board: release.board_name })
    await load()
  } catch (cause) {
    uploadError.value = formatApiError(cause)
  } finally {
    progress.value = ''
  }
}

function onChoose(event: Event) {
  const input = event.target as HTMLInputElement
  void upload([...input.files ?? []])
  input.value = ''
}

function onDrop(event: DragEvent) {
  dragging.value = false
  void upload([...event.dataTransfer?.files ?? []])
}

function startInstall(release: FirmwareRelease) {
  target.value = release
  installOpen.value = true
}

function startUsb(release: FirmwareRelease) {
  target.value = release
  usbOpen.value = true
}

function startDelete(release: FirmwareRelease) {
  target.value = release
  deleteOpen.value = true
}

async function remove() {
  if (!target.value) return
  try {
    await firmwareApi.remove(target.value.id)
    await load()
  } catch (cause) {
    error.value = formatApiError(cause)
  }
}

async function download(release: FirmwareRelease, kind: FirmwareArtifactKind) {
  try {
    const url = URL.createObjectURL(await firmwareApi.file(release.id, kind))
    const anchor = document.createElement('a')
    anchor.href = url
    anchor.download = `${release.id}-${kind}.bin`
    anchor.click()
    URL.revokeObjectURL(url)
  } catch (cause) {
    error.value = formatApiError(cause)
  }
}

function megabytes(size: number) {
  return `${(size / 1_048_576).toFixed(1)} MB`
}

onMounted(() => {
  void load()
  timer = setInterval(() => { if (updating.value.length) void load() }, 5000)
})
onBeforeUnmount(() => {
  clearInterval(timer)
  activeRequest?.abort()
})
</script>

<template>
  <section class="studio-directory" data-directory="devices">
    <DirectoryHero tone="devices" :eyebrow="t('directoryUi.devicesEyebrow')" :title="t('firmware.title')" :intro="t('firmware.intro')" :stats="heroStats" :back="{ to: { name: 'devices' }, label: t('nav.devices') }">
      <template #actions>
        <button type="button" class="hero-ghost" @click="load"><RefreshCw :size="16" aria-hidden="true" />{{ t('common.refresh') }}</button>
      </template>
    </DirectoryHero>

    <label class="firmware-drop" :data-dragging="dragging" @dragover.prevent="dragging = true" @dragleave="dragging = false" @drop.prevent="onDrop">
      <FileUp :size="24" aria-hidden="true" />
      <strong>{{ progress || t('firmware.dropTitle') }}</strong>
      <span>{{ t('firmware.dropHint') }}</span>
      <input type="file" multiple class="sr-only" data-firmware-files :aria-label="t('firmware.upload')" :disabled="!!progress" @change="onChoose" />
    </label>
    <p v-if="uploadError" role="alert" class="text-sm text-danger-foreground">{{ uploadError }}</p>
    <p v-if="uploaded" role="status" class="text-sm text-success-foreground">{{ uploaded }}</p>

    <CardListSkeleton v-if="loading" />
    <div v-else-if="!releases.length" class="directory-empty text-center">
      <span class="directory-empty-icon"><Package :size="28" :stroke-width="1.6" aria-hidden="true" /></span>
      <p>{{ t('firmware.empty') }}</p>
    </div>
    <section v-for="[board, items] in boards" v-else :key="board" class="studio-panel firmware-board">
      <h2><Cpu :size="16" aria-hidden="true" />{{ board }}</h2>
      <ul>
        <li v-for="release in items" :key="release.id" :data-firmware-release="release.id">
          <div class="firmware-release-info">
            <strong>{{ release.version }}</strong>
            <span>{{ t('firmware.build', { id: shortBuild(release.build_id) }) }} · {{ formatDateTime(new Date(release.created_at * 1000)) }}</span>
            <span v-if="release.devices_running || release.devices_pending">
              <template v-if="release.devices_running">{{ t('firmware.running', { count: release.devices_running }) }}</template>
              <template v-if="release.devices_running && release.devices_pending"> · </template>
              <template v-if="release.devices_pending">{{ t('firmware.pending', { count: release.devices_pending }) }}</template>
            </span>
          </div>
          <Button size="sm" @click="startInstall(release)"><HardDriveUpload class="size-4" aria-hidden="true" />{{ t('firmware.install') }}</Button>
          <Button v-if="release.artifacts.some(artifact => artifact.kind === 'full')" size="sm" variant="outline" data-firmware-usb @click="startUsb(release)"><Usb class="size-4" aria-hidden="true" />{{ t('firmware.usb.open') }}</Button>
          <ActionMenu :label="t('common.actions')" panel-width="17rem">
            <MenuItem v-for="artifact in release.artifacts" :key="artifact.kind" @select="download(release, artifact.kind)">
              <Download class="size-4" aria-hidden="true" />{{ t('firmware.download', { kind: t(`firmware.kind.${artifact.kind}`) }) }} ({{ megabytes(artifact.size) }})
            </MenuItem>
            <MenuItem variant="danger" @select="startDelete(release)"><Trash2 class="size-4" aria-hidden="true" />{{ t('firmware.delete') }}</MenuItem>
          </ActionMenu>
        </li>
      </ul>
    </section>

    <InstallFirmwareDialog v-model="installOpen" :release="target" :devices="devices" @installed="load" />
    <UsbFlashDialog v-model="usbOpen" :release="target" />
    <ConfirmDialog v-model="deleteOpen" :title="t('firmware.deleteTitle', { version: target?.version ?? '' })" :description="t('firmware.deleteDescription')" :confirm-label="t('firmware.delete')" tone="danger" @confirm="remove" />
  </section>
</template>

<style scoped src="@/styles/shared/studio-directory.css"></style>

<style scoped>
.firmware-drop { display: grid; justify-items: center; gap: 6px; padding: 26px; border: 1.5px dashed var(--border); border-radius: 20px; color: var(--muted-foreground); font-size: 13px; text-align: center; cursor: pointer; }
.firmware-drop strong { color: var(--foreground); font-size: 14px; font-weight: 600; }
.firmware-drop:hover, .firmware-drop[data-dragging="true"], .firmware-drop:focus-within { border-color: var(--studio-cyan); background: color-mix(in oklab, var(--studio-cyan) 8%, transparent); }
.firmware-board { padding: 18px 22px; border-radius: 20px; }
.firmware-board h2 { display: flex; align-items: center; gap: 8px; font-size: 15px; font-weight: 600; overflow-wrap: anywhere; }
.firmware-board li { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 12px 0; }
.firmware-board li + li { border-top: 1px solid var(--border); }
.firmware-board li:last-child { padding-bottom: 0; }
.firmware-release-info { flex: 1 1 260px; min-width: 0; }
.firmware-board li strong { font-size: 14px; }
.firmware-board li div > span { display: block; color: var(--muted-foreground); font-size: 12px; }
</style>
