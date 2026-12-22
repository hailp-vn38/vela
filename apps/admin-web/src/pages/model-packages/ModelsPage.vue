<script setup lang="ts">
import { CheckCircle2, Download, HardDrive, Loader2, Trash2, X } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import { modelsApi, type ModelPackageItem, type ModelPackageState } from '@/api/models'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'

const { t, providerTypeLabel } = useI18n()
const stateKeys: Record<ModelPackageState, MessageKey> = {
  not_installed: 'models.state.notInstalled',
  downloading: 'models.state.downloading',
  installed: 'models.state.installed',
  failed: 'models.state.failed',
}
const items = ref<ModelPackageItem[]>([])
const loading = ref(true)
const error = ref('')
const busy = ref<Record<string, boolean>>({})
const removeTarget = ref<ModelPackageItem | null>(null)
const removeOpen = ref(false)
let timer: ReturnType<typeof setTimeout> | undefined
let controller: AbortController | undefined

const installedCount = computed(() => items.value.filter((item) => item.state === 'installed').length)
const downloadingCount = computed(() => items.value.filter((item) => item.state === 'downloading').length)
const heroStats = computed(() => [
  { label: t('models.statInstalled'), value: `${installedCount.value}/${items.value.length}`, icon: HardDrive },
  { label: t('models.statDownloading'), value: downloadingCount.value, icon: Download },
])

async function load() {
  controller?.abort()
  controller = new AbortController()
  try {
    items.value = await modelsApi.list(controller.signal)
    error.value = ''
  } catch (cause) {
    if ((cause as Error).name !== 'AbortError') error.value = formatApiError(cause)
  } finally {
    loading.value = false
    schedule()
  }
}

/** Polls once a second only while a download runs. */
function schedule() {
  clearTimeout(timer)
  if (downloadingCount.value > 0) timer = setTimeout(() => void load(), 1000)
}

async function act(item: ModelPackageItem, action: () => Promise<unknown>) {
  busy.value = { ...busy.value, [item.adapter]: true }
  try {
    await action()
    error.value = ''
  } catch (cause) {
    error.value = formatApiError(cause)
  } finally {
    busy.value = { ...busy.value, [item.adapter]: false }
    await load()
  }
}

function askRemove(item: ModelPackageItem) {
  removeTarget.value = item
  removeOpen.value = true
}

function confirmRemove() {
  const item = removeTarget.value
  if (item) void act(item, () => modelsApi.remove(item.adapter))
}

function formatBytes(value: number) {
  const units = ['B', 'KiB', 'MiB', 'GiB']
  let size = value
  let unit = 0
  while (size >= 1024 && unit < units.length - 1) {
    size /= 1024
    unit += 1
  }
  return `${size.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`
}

function percent(item: ModelPackageItem) {
  const progress = item.progress
  if (!progress?.current_file_expected_bytes) return null
  return Math.min(100, Math.round((progress.current_file_bytes * 100) / progress.current_file_expected_bytes))
}

onMounted(() => void load())
onBeforeUnmount(() => {
  clearTimeout(timer)
  controller?.abort()
})
</script>

<template>
  <div class="space-y-5">
    <DirectoryHero tone="providers" :eyebrow="t('models.eyebrow')" :title="t('models.title')" :intro="t('models.description')" :stats="heroStats" :back="{ to: { name: 'providers' }, label: t('nav.providers') }" />

    <p v-if="error" class="rounded-lg border border-danger/30 bg-danger/10 p-3 text-sm text-danger" role="alert">{{ error }}</p>
    <p v-if="loading" class="text-sm text-muted-foreground">{{ t('models.loading') }}</p>

    <ul v-else class="grid gap-3 md:grid-cols-2" data-model-list>
      <li v-for="item in items" :key="item.adapter" class="rounded-xl border bg-card p-4 text-card-foreground" :data-model="item.adapter">
        <div class="flex items-start justify-between gap-3">
          <div class="min-w-0">
            <p class="font-semibold">{{ item.display_name }}</p>
            <p class="text-xs text-muted-foreground">{{ providerTypeLabel(item.type) }} · <code>{{ item.adapter }}</code></p>
          </div>
          <Badge :variant="item.state === 'installed' ? 'success' : item.state === 'failed' ? 'danger' : 'outline'" :data-model-state="item.state">
            <CheckCircle2 v-if="item.state === 'installed'" :size="12" aria-hidden="true" />
            <Loader2 v-else-if="item.state === 'downloading'" :size="12" class="animate-spin" aria-hidden="true" />
            {{ t(stateKeys[item.state]) }}
          </Badge>
        </div>

        <div v-if="item.state === 'downloading' && item.progress" class="mt-3 space-y-1">
          <div class="h-2 overflow-hidden rounded-full bg-muted">
            <div class="h-full bg-primary transition-[width]" :style="{ width: `${percent(item) ?? 0}%` }" />
          </div>
          <p class="text-xs text-muted-foreground">
            {{ t('models.progress', { file: item.progress.current_file, percent: percent(item) ?? '…', total: formatBytes(item.progress.downloaded_bytes), done: item.progress.files_done }) }}
          </p>
        </div>
        <p v-else-if="item.state === 'installed'" class="mt-3 text-xs text-muted-foreground">{{ t('models.diskSize', { size: formatBytes(item.disk_bytes ?? 0) }) }}</p>
        <p v-else-if="item.state === 'failed'" class="mt-3 text-xs text-danger">{{ t('models.failed', { code: item.error ?? '' }) }}</p>

        <p v-if="item.used_by.length" class="mt-2 text-xs text-muted-foreground">{{ t('models.usedBy', { providers: item.used_by.join(', ') }) }}</p>

        <div class="mt-3 flex flex-wrap gap-2">
          <Button v-if="item.state === 'not_installed' || item.state === 'failed'" size="sm" :disabled="busy[item.adapter]" data-model-download @click="act(item, () => modelsApi.download(item.adapter))">
            <Download :size="14" aria-hidden="true" />{{ t('models.download') }}
          </Button>
          <Button v-if="item.state === 'downloading'" size="sm" variant="outline" :disabled="busy[item.adapter]" data-model-cancel @click="act(item, () => modelsApi.cancel(item.adapter))">
            <X :size="14" aria-hidden="true" />{{ t('models.cancel') }}
          </Button>
          <Button v-if="item.state === 'installed'" size="sm" variant="outline" :disabled="busy[item.adapter] || item.used_by.length > 0" :title="item.used_by.length ? t('models.removeBlocked') : undefined" data-model-remove @click="askRemove(item)">
            <Trash2 :size="14" aria-hidden="true" />{{ t('models.remove') }}
          </Button>
        </div>
      </li>
    </ul>

    <ConfirmDialog
      v-model="removeOpen"
      tone="danger"
      :title="t('models.removeTitle', { name: removeTarget?.display_name ?? '' })"
      :description="t('models.removeDescription')"
      :confirm-label="t('models.remove')"
      @confirm="confirmRemove"
    />
  </div>
</template>
