<script setup lang="ts">
import { Activity, AlertTriangle, Boxes, Check, ExternalLink, KeyRound, MoreHorizontal, Pencil, Plus, Power, RefreshCw, Trash2, X } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'

import { formatApiError, isApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { CreatedInferenceApiKey, InferenceApiModel, InferenceApiStatus } from '@/api/types/inference-api'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import SecretRevealModal from '@/components/admin/SecretRevealModal.vue'
import CopyButton from '@/components/admin/CopyButton.vue'
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import { ActionMenu, MenuItem } from '@/components/ui/action-menu'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { useI18n } from '@/composables/useI18n'
import { notify, useErrorToast } from '@/composables/useNotify'
import { vendorMeta } from '@/pages/gateway/llmGatewayUi'

import CreateKeyModal from './CreateKeyModal.vue'
import InferenceApiTabs from './InferenceApiTabs.vue'
import {
  CONFIG_SNIPPET,
  QUICKSTART_LANGUAGES,
  isValidAlias,
  quickstartSnippet,
  type QuickstartLanguage,
} from './inferenceApiUi'

const router = useRouter()
const { t } = useI18n()

// Vue has no autofocus for elements inserted after mount; the alias editor focuses itself.
const vFocus = { mounted: (el: HTMLElement) => el.focus() }

const status = ref<InferenceApiStatus | null>(null)
const models = ref<InferenceApiModel[]>([])
const activeKeyCount = ref<number | null>(null)
const requests24h = ref<number | null>(null)
const loading = ref(true)
const errorMessage = ref('')
useErrorToast(() => errorMessage.value, { retry: () => load() })

const basePath = computed(() => status.value?.base_path ?? '/v1')
const baseUrl = computed(() => `${window.location.origin}${basePath.value}`)
const sampleModel = computed(() => {
  const model = models.value.find((item) => item.alias) ?? models.value[0]
  return model ? (model.alias ?? model.model_id) : '<model-id>'
})
const quickstartLanguage = ref<QuickstartLanguage>('curl')

const heroStats = computed(() => [
  {
    label: t('inferenceApi.stat.status'),
    value: status.value ? (status.value.enabled ? t('inferenceApi.stat.statusOn') : t('inferenceApi.stat.statusOff')) : '—',
    icon: Power,
  },
  {
    label: t('inferenceApi.stat.activeKeys'),
    value: activeKeyCount.value ?? '—',
    icon: KeyRound,
    hint: t('inferenceApi.stat.activeKeysDesc'),
  },
  {
    label: t('inferenceApi.stat.models'),
    value: models.value.length,
    icon: Boxes,
    hint: t('inferenceApi.stat.modelsDesc'),
  },
  {
    label: t('inferenceApi.stat.requests24h'),
    value: requests24h.value ?? '—',
    icon: Activity,
    hint: t('inferenceApi.stat.requests24hDesc'),
  },
])

async function load() {
  loading.value = true
  errorMessage.value = ''
  try {
    const [statusRes, modelsRes, keysRes] = await Promise.all([
      inferenceApi.status(),
      inferenceApi.listModels(),
      inferenceApi.listKeys(),
    ])
    status.value = statusRes.status
    models.value = modelsRes.models
    activeKeyCount.value = keysRes.keys.filter((key) => key.enabled).length
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  } finally {
    loading.value = false
  }
  void loadRequests()
}

async function loadRequests() {
  try {
    const res = await inferenceApi.usage({ range: '24h', bucket: 'hour' })
    requests24h.value = res.usage.totals.requests
  } catch {
    requests24h.value = null
  }
}

function replaceModel(next: InferenceApiModel) {
  models.value = models.value.map((model) => (model.provider_key === next.provider_key ? next : model))
}

// Alias editing

const editingKey = ref<string | null>(null)
const aliasDraft = ref('')
const aliasServerError = ref('')
const savingKey = ref<string | null>(null)

const aliasDraftValid = computed(() => isValidAlias(aliasDraft.value))
const aliasMessage = computed(() => {
  if (aliasServerError.value) return aliasServerError.value
  if (aliasDraft.value && !aliasDraftValid.value) return t('inferenceApi.alias.invalid')
  return ''
})

function startAliasEdit(model: InferenceApiModel) {
  editingKey.value = model.provider_key
  aliasDraft.value = model.alias ?? ''
  aliasServerError.value = ''
}

function cancelAliasEdit() {
  editingKey.value = null
  aliasDraft.value = ''
  aliasServerError.value = ''
}

function onAliasInput(event: Event) {
  aliasDraft.value = (event.target as HTMLInputElement).value.toLowerCase()
  aliasServerError.value = ''
}

function aliasErrorText(cause: unknown): string {
  if (isApiError(cause) && cause.code === 'alias_conflict') return t('inferenceApi.alias.conflict')
  if (isApiError(cause) && cause.code === 'invalid_alias') return t('inferenceApi.alias.invalidServer')
  return ''
}

async function saveAlias(model: InferenceApiModel) {
  if (!aliasDraftValid.value || savingKey.value) return
  savingKey.value = model.provider_key
  aliasServerError.value = ''
  try {
    const res = await inferenceApi.setAlias(model.provider_key, aliasDraft.value)
    replaceModel(res.model)
    cancelAliasEdit()
    notify.success(t('inferenceApi.alias.saved'))
  } catch (cause) {
    const inline = aliasErrorText(cause)
    if (inline) aliasServerError.value = inline
    else notify.error(formatApiError(cause))
  } finally {
    savingKey.value = null
  }
}

function onAliasKeydown(event: KeyboardEvent, model: InferenceApiModel) {
  if (event.key === 'Enter') {
    event.preventDefault()
    void saveAlias(model)
  } else if (event.key === 'Escape') {
    cancelAliasEdit()
  }
}

// Alias removal

const pendingRemoval = ref<InferenceApiModel | null>(null)
const removalOpen = computed({
  get: () => pendingRemoval.value !== null,
  set: (open: boolean) => {
    if (!open) pendingRemoval.value = null
  },
})

async function removeAlias() {
  const model = pendingRemoval.value
  if (!model) return
  pendingRemoval.value = null
  try {
    await inferenceApi.deleteAlias(model.provider_key)
    replaceModel({ ...model, alias: null })
    notify.success(t('inferenceApi.alias.removed'))
  } catch (cause) {
    notify.error(formatApiError(cause))
  }
}

function openPool(model: InferenceApiModel) {
  void router.push({ name: 'llm-gateway-model', params: { providerKey: model.provider_key } })
}

// Create key

const createOpen = ref(false)
// The secret lives here only while the reveal modal is open; closing it moves on to the Keys page.
const revealed = ref<{ name: string; secret: string } | null>(null)
const revealTitle = computed(() =>
  revealed.value ? t('inferenceApi.reveal.title', { name: revealed.value.name }) : '',
)

function createKey() {
  createOpen.value = true
}

function onKeyCreated(res: CreatedInferenceApiKey) {
  revealed.value = { name: res.key.name, secret: res.secret }
}

function closeReveal() {
  revealed.value = null
  void router.push({ name: 'inference-api-keys' })
}

onMounted(() => {
  void load()
})
</script>

<template>
  <section class="space-y-4" data-testid="inference-api-page">
    <DirectoryHero
      tone="inference"
      :eyebrow="t('inferenceApi.eyebrow')"
      :title="t('inferenceApi.title')"
      :intro="t('inferenceApi.intro')"
      :stats="heroStats"
    >
      <template #actions>
        <button type="button" class="hero-primary" data-action="create-key" @click="createKey">
          <Plus :size="16" aria-hidden="true" />{{ t('inferenceApi.action.createKey') }}
        </button>
        <button type="button" class="hero-ghost" data-action="refresh" :disabled="loading" @click="load">
          <RefreshCw :size="16" :class="{ 'animate-spin': loading }" aria-hidden="true" />{{ t('inferenceApi.action.refresh') }}
        </button>
      </template>
    </DirectoryHero>

    <InferenceApiTabs />

    <div
      v-if="loading"
      data-inference-api-skeleton
      role="status"
      aria-busy="true"
      :aria-label="t('common.loading')"
      class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_315px]"
    >
      <div class="studio-panel card-shimmer h-64 p-4" aria-hidden="true" />
      <div class="space-y-3.5">
        <div class="studio-panel card-shimmer h-44 p-4" aria-hidden="true" />
        <div class="studio-panel card-shimmer h-56 p-4" aria-hidden="true" />
      </div>
    </div>

    <div
      v-else-if="errorMessage"
      data-testid="inference-api-error"
      role="alert"
      class="studio-panel flex flex-wrap items-center justify-between gap-3 p-4"
    >
      <div class="flex items-start gap-2.5">
        <AlertTriangle class="mt-0.5 size-4 shrink-0 text-danger" aria-hidden="true" />
        <div>
          <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.error.title') }}</p>
          <p class="text-xs text-muted-foreground">{{ errorMessage }}</p>
        </div>
      </div>
      <Button variant="outline" size="sm" @click="load">{{ t('inferenceApi.error.retry') }}</Button>
    </div>

    <div v-else class="space-y-4">
      <div
        v-if="status && !status.enabled"
        data-testid="inference-api-disabled-banner"
        class="rounded-2xl border border-warning/40 bg-warning/10 p-4"
      >
        <div class="flex items-start gap-2.5">
          <AlertTriangle class="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
          <div class="min-w-0 flex-1 space-y-2">
            <div>
              <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.banner.disabledTitle') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('inferenceApi.banner.disabledDesc') }}</p>
            </div>
            <div class="flex items-start gap-2">
              <pre class="min-w-0 flex-1 overflow-x-auto rounded-lg border border-border/70 bg-surface px-3 py-2 font-mono text-xs text-foreground">{{ CONFIG_SNIPPET }}</pre>
              <CopyButton :value="CONFIG_SNIPPET" />
            </div>
            <p class="text-[11px] text-muted-foreground">{{ t('inferenceApi.banner.restartNote') }}</p>
          </div>
        </div>
      </div>

      <div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_315px]">
        <section class="studio-panel overflow-hidden">
          <div class="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-4 py-3">
            <div>
              <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.models.title') }}</h2>
              <p class="text-xs text-muted-foreground">{{ t('inferenceApi.models.subtitle') }}</p>
            </div>
            <Button variant="outline" size="sm" class="h-7 px-2.5 text-xs" data-action="manage-pools" @click="router.push({ name: 'llm-gateway-pools' })">
              {{ t('inferenceApi.models.manage') }}
            </Button>
          </div>

          <div v-if="models.length === 0" class="flex flex-col items-center gap-3 px-6 py-10 text-center">
            <span class="flex size-12 items-center justify-center rounded-full bg-muted text-muted-foreground">
              <Boxes class="size-5" aria-hidden="true" />
            </span>
            <div>
              <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.models.empty.title') }}</p>
              <p class="mt-1 text-xs text-muted-foreground">{{ t('inferenceApi.models.empty.desc') }}</p>
            </div>
            <Button size="sm" data-action="add-pool-model" @click="router.push({ name: 'llm-gateway-model-create' })">
              {{ t('inferenceApi.models.empty.action') }}
            </Button>
          </div>

          <ul v-else class="divide-y divide-border/60">
            <li
              v-for="model in models"
              :key="model.provider_key"
              :data-model-id="model.model_id"
              class="grid gap-2 px-4 py-3 text-xs md:grid-cols-[minmax(0,0.8fr)_minmax(0,1.6fr)_minmax(0,1.2fr)_auto] md:items-center md:gap-3"
            >
              <div class="flex min-w-0 items-center gap-2">
                <span
                  class="inline-flex size-7 shrink-0 items-center justify-center rounded-lg border font-mono text-[10px] font-extrabold"
                  :class="vendorMeta(model.vendor).logoClass"
                  :title="model.vendor"
                >
                  {{ vendorMeta(model.vendor).short }}
                </span>
                <span class="truncate text-sm font-medium text-foreground">{{ model.display_name }}</span>
              </div>

              <div class="group flex min-w-0 items-center gap-1.5">
                <code class="min-w-0 truncate font-mono text-[11px] text-muted-foreground">{{ model.model_id }}</code>
                <CopyButton :value="model.model_id" :label="model.model_id" class="opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100" />
              </div>

              <div class="min-w-0">
                <template v-if="editingKey === model.provider_key">
                  <div class="flex items-center gap-1.5">
                    <input
                      v-focus
                      data-alias-input
                      :value="aliasDraft"
                      :placeholder="t('inferenceApi.alias.placeholder')"
                      :disabled="savingKey === model.provider_key"
                      :aria-invalid="aliasDraft !== '' && !aliasDraftValid"
                      aria-label="Alias"
                      class="h-7 min-w-0 flex-1 rounded-md border bg-background px-2 font-mono text-xs"
                      :class="aliasDraft !== '' && !aliasDraftValid ? 'border-danger' : 'border-border'"
                      @input="onAliasInput"
                      @keydown="onAliasKeydown($event, model)"
                    />
                    <button
                      type="button"
                      data-action="save-alias"
                      :aria-label="t('inferenceApi.alias.save')"
                      :disabled="!aliasDraftValid || savingKey === model.provider_key"
                      class="inline-flex size-7 items-center justify-center rounded-md border border-border text-success disabled:opacity-40"
                      @click="saveAlias(model)"
                    >
                      <Check class="size-3.5" aria-hidden="true" />
                    </button>
                    <button
                      type="button"
                      data-action="cancel-alias"
                      :aria-label="t('inferenceApi.alias.cancel')"
                      class="inline-flex size-7 items-center justify-center rounded-md border border-border text-muted-foreground"
                      @click="cancelAliasEdit"
                    >
                      <X class="size-3.5" aria-hidden="true" />
                    </button>
                  </div>
                  <p v-if="aliasMessage" data-alias-error class="mt-1 text-[11px] text-danger">{{ aliasMessage }}</p>
                </template>
                <template v-else-if="model.alias">
                  <span :data-alias-chip="model.provider_key" class="inline-flex max-w-full items-center rounded border border-studio-violet/30 bg-studio-violet/10 px-1.5 py-0.5 font-mono text-[11px] text-studio-violet">
                    {{ model.alias }}
                  </span>
                </template>
                <button
                  v-else
                  type="button"
                  data-action="set-alias"
                  :data-provider-key="model.provider_key"
                  class="text-xs font-medium text-muted-foreground hover:text-foreground"
                  @click="startAliasEdit(model)"
                >
                  {{ t('inferenceApi.models.setAlias') }}
                </button>
              </div>

              <ActionMenu :label="t('inferenceApi.models.actions')" :data-model-actions="model.provider_key" class="justify-self-end">
                <template #trigger>
                  <MoreHorizontal class="size-4" aria-hidden="true" />
                </template>
                <MenuItem data-action="edit-alias" @select="startAliasEdit(model)">
                  <Pencil class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.models.editAlias') }}
                </MenuItem>
                <MenuItem v-if="model.alias" variant="danger" data-action="remove-alias" @select="pendingRemoval = model">
                  <Trash2 class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.models.removeAlias') }}
                </MenuItem>
                <MenuItem data-action="open-pool" @select="openPool(model)">
                  <ExternalLink class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.models.openPool') }}
                </MenuItem>
              </ActionMenu>
            </li>
          </ul>
        </section>

        <div class="space-y-4">
          <section class="studio-panel space-y-2 p-4">
            <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.connection.title') }}</h2>
            <div class="flex items-center gap-2">
              <code data-testid="inference-api-base-url" class="min-w-0 flex-1 truncate rounded-md border border-border/70 bg-surface px-2 py-1.5 font-mono text-xs text-foreground">{{ baseUrl }}</code>
              <CopyButton :value="baseUrl" />
            </div>
            <p class="text-xs text-muted-foreground">{{ t('inferenceApi.connection.auth') }}</p>
          </section>

          <section class="studio-panel space-y-3 p-4">
            <div>
              <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.quickstart.title') }}</h2>
              <p class="text-xs text-muted-foreground">{{ t('inferenceApi.quickstart.note') }}</p>
            </div>
            <Tabs v-model="quickstartLanguage">
              <TabsList class="w-full">
                <TabsTrigger v-for="language in QUICKSTART_LANGUAGES" :key="language" :value="language" class="text-xs">
                  {{ language === 'curl' ? 'curl' : language === 'python' ? 'Python' : 'Node' }}
                </TabsTrigger>
              </TabsList>
              <TabsContent v-for="language in QUICKSTART_LANGUAGES" :key="language" :value="language">
                <div class="relative">
                  <pre
                    :data-quickstart="language"
                    class="max-h-72 overflow-auto rounded-lg bg-surface p-3 pr-20 font-mono text-[11px] leading-relaxed text-foreground"
                  >{{ quickstartSnippet(language, baseUrl, sampleModel) }}</pre>
                  <CopyButton
                    :value="quickstartSnippet(language, baseUrl, sampleModel)"
                    class="absolute top-2 right-2"
                  />
                </div>
              </TabsContent>
            </Tabs>
            <p v-if="models.length === 0" class="text-[11px] text-muted-foreground">{{ t('inferenceApi.quickstart.noModel') }}</p>
          </section>
        </div>
      </div>
    </div>

    <CreateKeyModal v-model="createOpen" @created="onKeyCreated" />

    <SecretRevealModal
      :open="revealed !== null"
      :title="revealTitle"
      :secret="revealed?.secret ?? ''"
      @close="closeReveal"
    />

    <ConfirmDialog
      v-model="removalOpen"
      tone="danger"
      :title="pendingRemoval ? t('inferenceApi.alias.confirmTitle', { alias: pendingRemoval.alias ?? '' }) : ''"
      :description="pendingRemoval ? t('inferenceApi.alias.confirmDesc', { alias: pendingRemoval.alias ?? '' }) : ''"
      :confirm-label="t('inferenceApi.alias.confirmAction')"
      @confirm="removeAlias"
    />
  </section>
</template>
