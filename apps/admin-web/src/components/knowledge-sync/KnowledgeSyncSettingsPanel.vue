<script setup lang="ts">
import { GitBranch, Save } from '@lucide/vue'
import { KnowledgeSyncDeployKey, syncErrorMessage, syncStatusLabel, type SyncStatus } from '@vela/knowledge-ui'
import { computed, onMounted, reactive, ref } from 'vue'

import { knowledgeSyncApi } from '@/api/knowledge-sync'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { useI18n } from '@/composables/useI18n'

const { t, locale } = useI18n()
const loading = ref(true)
const busy = ref(false)
const managedByConfig = ref(false)
const status = ref<SyncStatus>({ type: 'disabled', reason: 'not_configured' })
const failure = ref<unknown>(null)
const saved = ref(false)
const form = reactive({ remote_url: '', branch: 'main', auto: false, interval_min: 5 })
const lang = computed(() => locale.value === 'vi' ? 'vi' : 'en')
const statusLabel = computed(() => syncStatusLabel(status.value, lang.value))
const errorLabel = computed(() => failure.value ? syncErrorMessage(failure.value, lang.value) : '')

async function load() {
  loading.value = true
  try {
    const view = await knowledgeSyncApi.view()
    status.value = view.status
    managedByConfig.value = view.configuration.managed_by_config ?? false
    Object.assign(form, {
      remote_url: view.configuration.remote_url,
      branch: view.configuration.branch,
      auto: view.configuration.auto,
      interval_min: view.configuration.interval_min,
    })
  } catch (cause) {
    failure.value = cause
  } finally { loading.value = false }
}

async function act(work: () => Promise<void>) {
  busy.value = true
  failure.value = null
  saved.value = false
  try { await work() } catch (cause) { failure.value = cause } finally { busy.value = false }
}

const save = () => act(async () => {
  status.value = await knowledgeSyncApi.configure({ ...form })
  saved.value = true
})
const disable = () => act(async () => {
  await knowledgeSyncApi.disable()
  await load()
})

onMounted(load)
</script>

<template>
  <Card data-knowledge-sync-settings>
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <GitBranch class="size-5 text-studio-violet" aria-hidden="true" />
        <span>{{ t('knowledgeSync.settingsTitle') }}</span>
        <Badge v-if="!loading" variant="outline" class="ml-auto font-normal">{{ statusLabel }}</Badge>
      </CardTitle>
      <CardDescription>{{ t('knowledgeSync.settingsBody') }}</CardDescription>
    </CardHeader>
    <CardContent>
      <p v-if="loading" class="text-sm text-muted-foreground" role="status">{{ t('knowledgeSync.loading') }}</p>
      <dl v-else-if="managedByConfig" class="grid grid-cols-[max-content_minmax(0,1fr)] gap-x-4 gap-y-1 text-sm">
        <dt class="font-medium">{{ t('knowledgeSync.remote') }}</dt><dd class="break-all">{{ form.remote_url || '—' }}</dd>
        <dt class="font-medium">{{ t('knowledgeSync.branch') }}</dt><dd>{{ form.branch }}</dd>
        <dt class="font-medium">{{ t('knowledgeSync.interval') }}</dt><dd>{{ form.interval_min }}</dd>
        <dd class="col-span-2 pt-2 text-xs text-muted-foreground">{{ t('knowledgeSync.configInToml') }}</dd>
      </dl>
      <form v-else class="space-y-4" data-testid="sync-settings-form" @submit.prevent="save">
        <div class="grid gap-4 sm:grid-cols-[minmax(0,3fr)_minmax(0,1fr)]">
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ t('knowledgeSync.remote') }}</span>
            <input v-model.trim="form.remote_url" class="admin-input h-10 w-full" type="text" required
              placeholder="git@github.com:owner/repo.git" data-sync-remote>
          </label>
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ t('knowledgeSync.branch') }}</span>
            <input v-model.trim="form.branch" class="admin-input h-10 w-full" type="text" required data-sync-branch>
          </label>
        </div>
        <KnowledgeSyncDeployKey :backend="knowledgeSyncApi" :remote-url="form.remote_url" :branch="form.branch" />
        <div class="grid gap-4 sm:grid-cols-2">
          <label class="flex items-center gap-2 text-sm">
            <input v-model="form.auto" type="checkbox" data-sync-auto>
            <span class="font-medium">{{ t('knowledgeSync.auto') }}</span>
          </label>
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ t('knowledgeSync.interval') }}</span>
            <input v-model.number="form.interval_min" class="admin-input h-10 w-full" type="number" min="1" max="1440" required>
          </label>
        </div>
        <p v-if="errorLabel" role="alert" class="text-sm text-destructive">{{ errorLabel }}</p>
        <p v-else-if="saved" role="status" class="text-sm text-emerald-600">{{ t('knowledgeSync.saved') }}</p>
        <div class="flex flex-wrap justify-end gap-2 border-t border-border pt-4">
          <Button v-if="form.auto || status.type !== 'disabled'" type="button" variant="outline" size="sm" :disabled="busy" @click="disable">
            {{ t('knowledgeSync.disable') }}
          </Button>
          <Button type="submit" size="sm" :disabled="busy" data-sync-save>
            <Save class="size-4" aria-hidden="true" />
            {{ t('knowledgeSync.save') }}
          </Button>
        </div>
      </form>
    </CardContent>
  </Card>
</template>
