<script setup lang="ts">
import { ExternalLink, Eye, MessagesSquare, Save, Settings } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'

import { agentJobsApi } from '@/api/agent-jobs'
import { formatApiError, isApiError } from '@/api/errors'
import type { BackgroundSettings } from '@/api/types/agent-jobs'
import DetailHeader from '@/components/admin/DetailHeader.vue'
import KnowledgeMcpPanel from '@/components/knowledge-mcp/KnowledgeMcpPanel.vue'
import KnowledgeReviewPanel from '@/components/knowledge-review/KnowledgeReviewPanel.vue'
import KnowledgeSyncSettingsPanel from '@/components/knowledge-sync/KnowledgeSyncSettingsPanel.vue'
import ProviderSelect from '@/components/providers/ProviderSelect.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { useErrorToast, useSuccessToast } from '@/composables/useNotify'
import { chatProviderOptions, findProvider } from '@/pages/background/backgroundAgentUtils'

const router = useRouter()
const { t } = useI18n()

const settings = ref<BackgroundSettings | null>(null)
const selected = ref<string | null>(null)
const loading = ref(true)
const saving = ref(false)
const error = ref('')
useErrorToast(() => error.value, { title: () => t('jobUi.loadFailed'), retry: () => load() })
const notice = ref('')
useSuccessToast(() => notice.value, { onDismiss: () => (notice.value = '') })

let controller: AbortController | undefined

const options = computed(() => chatProviderOptions(settings.value?.llm_providers ?? []))
const provider = computed(() => findProvider(options.value, selected.value))
const dirty = computed(() =>
  Boolean(settings.value && (settings.value.wiki_chat_llm_provider ?? null) !== selected.value),
)

async function load() {
  controller?.abort()
  const pending = new AbortController()
  controller = pending
  loading.value = true
  error.value = ''
  try {
    const config = await agentJobsApi.settings(pending.signal)
    if (pending.signal.aborted) return
    settings.value = config
    selected.value = config.wiki_chat_llm_provider ?? null
  } catch (cause) {
    if (!pending.signal.aborted) error.value = formatApiError(cause)
  } finally {
    if (controller === pending) loading.value = false
  }
}

async function save() {
  const current = settings.value
  if (!current || !dirty.value || saving.value) return
  saving.value = true
  notice.value = ''
  error.value = ''
  try {
    const result = await agentJobsApi.updateSettings({
      orchestrator_llm_provider: current.orchestrator_llm_provider,
      worker_llm_provider: current.worker_llm_provider,
      // An empty string clears the selection; omitting the field keeps it.
      wiki_chat_llm_provider: selected.value ?? '',
    }, current.revision)
    settings.value = { ...result, llm_providers: result.llm_providers ?? current.llm_providers }
    selected.value = result.wiki_chat_llm_provider ?? null
    notice.value = t('jobUi.saved')
  } catch (cause) {
    error.value = formatApiError(cause)
    if (isApiError(cause) && cause.status === 409) await load()
  } finally {
    saving.value = false
  }
}

onMounted(() => { void load() })
onBeforeUnmount(() => controller?.abort())
</script>

<template>
  <section class="mx-auto w-full max-w-6xl space-y-4">
    <DetailHeader theme="providers" :title="t('knowledgeSettings.title')" :back-label="t('knowledgeSettings.back')"
      @back="router.push({ name: 'knowledge' })">
      <template #icon>
        <div class="grid size-9 shrink-0 place-items-center rounded-xl bg-studio-violet/15 text-studio-violet">
          <Settings class="size-4.5" aria-hidden="true" />
        </div>
      </template>
      <template #details>
        <span class="font-semibold uppercase tracking-wider text-studio-violet">{{ t('knowledgeSettings.eyebrow') }}</span>
        <span aria-hidden="true"> · </span>
        <span>{{ t('knowledgeSettings.subtitle') }}</span>
      </template>
    </DetailHeader>

    <KnowledgeReviewPanel />

    <div v-if="loading && !settings" class="studio-panel p-6 text-center text-sm text-muted-foreground" role="status">
      {{ t('common.loading') }}
    </div>

    <div v-else-if="settings" class="studio-panel grid overflow-hidden md:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
      <div class="space-y-3 border-b border-border bg-studio-violet/8 p-5 md:border-b-0 md:border-r">
        <div class="grid size-11 place-items-center rounded-2xl bg-studio-violet/15 text-studio-violet">
          <MessagesSquare class="size-5" aria-hidden="true" />
        </div>
        <h2 class="text-base font-semibold">{{ t('knowledgeSettings.chatTitle') }}</h2>
        <p class="text-xs leading-relaxed text-muted-foreground">{{ t('knowledgeSettings.chatBody') }}</p>
        <Badge variant="outline">
          <Eye class="mr-1 size-3" aria-hidden="true" />
          {{ t('knowledgeSettings.readOnly') }}
        </Badge>
      </div>

      <div class="flex flex-col gap-4 p-5">
        <label class="block space-y-1.5">
          <span class="block text-xs font-semibold">{{ t('knowledgeSettings.modelLabel') }}</span>
          <ProviderSelect v-model="selected" kind="llm" :options="options" value-key="ref"
            :placeholder="t('jobUi.chooseProvider')" class="admin-input h-10 text-sm" data-wiki-chat-provider
            :disabled="saving" />
          <span class="block text-xs text-muted-foreground">{{ t('knowledgeSettings.modelHint') }}</span>
        </label>

        <div v-if="provider" class="flex flex-wrap items-center gap-1.5 text-xs">
          <Badge v-if="provider.model" variant="secondary">model: {{ provider.model }}</Badge>
          <Badge v-for="tag in provider.tags ?? []" :key="tag" variant="outline">{{ tag }}</Badge>
          <Badge v-if="provider.context_limit_tokens" variant="outline">Context {{ provider.context_limit_tokens }}</Badge>
        </div>
        <p v-else-if="!selected" class="rounded-lg border border-dashed border-border px-3 py-2 text-xs text-muted-foreground">
          {{ t('knowledgeSettings.notSet') }}
        </p>

        <div class="mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
          <Button variant="ghost" size="sm" @click="router.push({ name: 'providers', query: { type: 'llm' } })">
            <ExternalLink class="size-4" aria-hidden="true" />
            {{ t('jobUi.manageProviders') }}
          </Button>
          <div class="flex gap-2">
            <Button v-if="dirty" variant="outline" size="sm" :disabled="saving"
              @click="selected = settings.wiki_chat_llm_provider ?? null">
              {{ t('knowledgeSettings.discard') }}
            </Button>
            <Button size="sm" :disabled="!dirty || saving" data-wiki-settings-save @click="save">
              <Save class="size-4" aria-hidden="true" />
              {{ t('jobUi.save') }}
            </Button>
          </div>
        </div>
      </div>
    </div>

    <KnowledgeSyncSettingsPanel />

    <KnowledgeMcpPanel />
  </section>
</template>
