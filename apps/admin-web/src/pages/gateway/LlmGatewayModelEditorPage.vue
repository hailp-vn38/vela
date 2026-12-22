<script setup lang="ts">
import { Check, Info, Trash2 } from '@lucide/vue'
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { formatApiError } from '@/api/errors'
import { llmGatewayApi } from '@/api/llm-gateway'
import type {
  GatewayModelInput,
  GatewayModelView,
  GatewayPoolDetailView,
  GatewayUpstreamModel,
  GatewayVendor,
  GatewayVendorInfo,
  GatewayVendorModelPreset,
} from '@/api/types/llm-gateway'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import DetailHero from '@/components/admin/DetailHero.vue'
import { Cpu as HeroIcon } from '@lucide/vue'
import { useI18n } from '@/composables/useI18n'
import { useErrorToast } from '@/composables/useNotify'
import { ALL_CAPABILITY_TAGS } from './llmGatewayUi'

const route = useRoute()
const router = useRouter()
const { t } = useI18n()

const modelIdParam = computed(() => (route.params.modelId ? String(route.params.modelId) : ''))
const isCreateMode = computed(
  () => route.name === 'llm-gateway-model-create' || !modelIdParam.value,
)

const vendors = ref<GatewayVendorInfo[]>([])
const poolDetailsByVendor = ref<Partial<Record<GatewayVendor, GatewayPoolDetailView>>>({})
const upstreamByVendor = ref<
  Partial<Record<GatewayVendor, GatewayUpstreamModel[] | 'loading' | 'failed'>>
>({})
const existingModel = ref<GatewayModelView | null>(null)

const selectedVendor = ref<GatewayVendor>('openai_codex')
const modelId = ref('')
const displayName = ref('')
const tags = ref<string[]>(['chat'])
const reasoningEffort = ref('')
const maxTokens = ref<string | number>(8192)
const contextLimitTokens = ref<string | number>(128000)
const temperaturePercent = ref<string | number>('')
const firstByteMs = ref<string | number>('')
const idleMs = ref<string | number>('')
const maxTotalMs = ref<string | number>('')
const enabled = ref(true)
// A model typed outside the presets has no known tags: create asks the admin to confirm them.
const tagsConfirmed = ref(false)

const loading = ref(true)
const saving = ref(false)
const deleteOpen = ref(false)
const errorMessage = ref('')
useErrorToast(() => errorMessage.value, { retry: () => load() })

const vendorInfo = computed(
  () => vendors.value.find((v) => v.vendor === selectedVendor.value) ?? null,
)

const currentPresets = computed<GatewayVendorModelPreset[]>(
  () => poolDetailsByVendor.value[selectedVendor.value]?.preset_models ?? [],
)

const upstream = computed(() => upstreamByVendor.value[selectedVendor.value])
// The vendor's own list when it answered, otherwise the built-in presets.
const modelChoices = computed<GatewayUpstreamModel[]>(() =>
  Array.isArray(upstream.value) ? upstream.value : currentPresets.value,
)

const isPresetModel = computed(() =>
  currentPresets.value.some((preset) => preset.model === modelId.value.trim()),
)
const tagsLocked = computed(
  () => isCreateMode.value && !isPresetModel.value && !tagsConfirmed.value,
)
// Confirmation belongs to the model ID it was given for: a new ID needs its own confirmation.
watch(modelId, () => {
  if (isCreateMode.value) tagsConfirmed.value = false
})

function applyPreset(preset: GatewayVendorModelPreset) {
  modelId.value = preset.model
  displayName.value = preset.display_name
  tags.value = preset.tags.length ? [...preset.tags] : ['chat']
  reasoningEffort.value = preset.default_reasoning_effort ?? ''
  maxTokens.value = preset.default_max_tokens != null ? String(preset.default_max_tokens) : ''
  contextLimitTokens.value =
    preset.default_context_limit_tokens != null
      ? String(preset.default_context_limit_tokens)
      : ''
  temperaturePercent.value =
    preset.default_temperature_percent != null
      ? String(preset.default_temperature_percent)
      : ''
}

function applyChoice(choice: GatewayUpstreamModel) {
  const preset = currentPresets.value.find((p) => p.model === choice.model)
  if (preset) {
    applyPreset(preset)
    return
  }
  modelId.value = choice.model
  displayName.value = choice.display_name
  tags.value = ['chat']
  reasoningEffort.value = ''
  maxTokens.value = choice.max_tokens ?? ''
  contextLimitTokens.value = choice.context_limit_tokens ?? ''
  temperaturePercent.value = ''
}

function toggleTag(tag: string) {
  tagsConfirmed.value = true
  if (tags.value.includes(tag)) {
    if (tags.value.length > 1) {
      tags.value = tags.value.filter((item) => item !== tag)
    }
  } else {
    tags.value = [...tags.value, tag]
  }
}

async function ensurePoolDetail(vendor: GatewayVendor) {
  if (poolDetailsByVendor.value[vendor]) return poolDetailsByVendor.value[vendor]!
  try {
    const res = await llmGatewayApi.getPoolDetail(vendor)
    poolDetailsByVendor.value = {
      ...poolDetailsByVendor.value,
      [vendor]: res.pool,
    }
    return res.pool
  } catch {
    return null
  }
}

async function loadUpstreamModels(vendor: GatewayVendor) {
  const current = upstreamByVendor.value[vendor]
  if (current && current !== 'failed') return
  upstreamByVendor.value = { ...upstreamByVendor.value, [vendor]: 'loading' }
  let result: GatewayUpstreamModel[] | 'failed' = 'failed'
  try {
    const { models } = await llmGatewayApi.listUpstreamModels(vendor)
    if (models.length) result = models
  } catch {
    // The presets stay available.
  }
  upstreamByVendor.value = { ...upstreamByVendor.value, [vendor]: result }
}

function populateFromExisting(m: GatewayModelView) {
  existingModel.value = m
  selectedVendor.value = m.vendor
  modelId.value = m.model
  displayName.value = m.display_name
  tags.value = m.tags.length ? [...m.tags] : ['chat']
  reasoningEffort.value = m.reasoning_effort ?? ''
  maxTokens.value = m.max_tokens != null ? String(m.max_tokens) : ''
  contextLimitTokens.value =
    m.context_limit_tokens != null ? String(m.context_limit_tokens) : ''
  temperaturePercent.value =
    m.temperature_percent != null ? String(m.temperature_percent) : ''
  firstByteMs.value = m.first_byte_ms != null ? String(m.first_byte_ms) : ''
  idleMs.value = m.idle_ms != null ? String(m.idle_ms) : ''
  maxTotalMs.value = m.max_total_ms != null ? String(m.max_total_ms) : ''
  enabled.value = m.enabled
}

async function load() {
  loading.value = true
  errorMessage.value = ''
  try {
    const vendorRes = await llmGatewayApi.listVendors()
    vendors.value = vendorRes.vendors

    const queryVendor = String(route.query.vendor || '') as GatewayVendor
    if (isCreateMode.value) {
      const initialVendor: GatewayVendor =
        vendorRes.vendors.find((v) => v.vendor === queryVendor)?.vendor ??
        vendorRes.vendors[0]?.vendor ??
        'openai_codex'
      selectedVendor.value = initialVendor
      void loadUpstreamModels(initialVendor)
      const detail = await ensurePoolDetail(initialVendor)
      const presetQuery = String(route.query.preset || '').trim()
      if (presetQuery && detail) {
        const matchedPreset = detail.preset_models.find((p) => p.model === presetQuery)
        if (matchedPreset) {
          applyPreset(matchedPreset)
        } else {
          modelId.value = presetQuery
          displayName.value = presetQuery
        }
      }
    } else {
      const rowId = Number(modelIdParam.value)
      let found: GatewayModelView | null = null
      for (const v of vendorRes.vendors) {
        const match = (v.models ?? []).find((m) => m.id === rowId)
        if (match) {
          found = match
          break
        }
      }
      if (!found && queryVendor) {
        const detail = await ensurePoolDetail(queryVendor)
        found = detail?.models.find((m) => m.id === rowId) ?? null
      }
      if (found) {
        populateFromExisting(found)
        void ensurePoolDetail(found.vendor)
      }
    }
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  } finally {
    loading.value = false
  }
}

function onVendorChange() {
  if (!isCreateMode.value) return
  void ensurePoolDetail(selectedVendor.value)
  void loadUpstreamModels(selectedVendor.value)
}

function parseOptionalInt(raw: string | number): number | null {
  const trimmed = String(raw ?? '').trim()
  if (!trimmed) return null
  const num = Number(trimmed)
  return Number.isFinite(num) && num >= 0 ? Math.round(num) : null
}

async function saveModel() {
  const trimmedModel = modelId.value.trim()
  if (!trimmedModel) {
    errorMessage.value = t('llmGateway.modelModal.modelRequired')
    return
  }
  if (!tags.value.length) {
    errorMessage.value = t('llmGateway.modelModal.tagsRequired')
    return
  }
  if (tagsLocked.value) {
    errorMessage.value = t('llmGateway.modelPage.tagsUnconfirmed')
    return
  }

  saving.value = true
  errorMessage.value = ''
  const payload: GatewayModelInput = {
    model_ref: `${selectedVendor.value}/${trimmedModel}`,
    display_name: displayName.value.trim() || trimmedModel,
    tags: tags.value,
    reasoning_effort: reasoningEffort.value.trim() || null,
    max_tokens: parseOptionalInt(maxTokens.value),
    context_limit_tokens: parseOptionalInt(contextLimitTokens.value),
    temperature_percent: parseOptionalInt(temperaturePercent.value),
    first_byte_ms: parseOptionalInt(firstByteMs.value),
    idle_ms: parseOptionalInt(idleMs.value),
    max_total_ms: parseOptionalInt(maxTotalMs.value),
    // Not edited here, but a PUT replaces the whole row, so keep what the row already holds.
    timeout_profile: existingModel.value?.timeout_profile ?? null,
    options: existingModel.value?.options ?? null,
    enabled: enabled.value,
  }

  try {
    if (isCreateMode.value) {
      await llmGatewayApi.createModel(payload)
    } else if (existingModel.value) {
      await llmGatewayApi.replaceModel(existingModel.value.id, payload)
    }
    goBack()
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  } finally {
    saving.value = false
  }
}

async function confirmDeleteModel() {
  if (!existingModel.value) return
  saving.value = true
  errorMessage.value = ''
  try {
    await llmGatewayApi.deleteModel(existingModel.value.id)
    deleteOpen.value = false
    goBack()
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  } finally {
    saving.value = false
  }
}

// Opened from the Models list (or created there without a vendor): return to it; otherwise to the pool's models tab.
const fromModels = computed(
  () => route.query.from === 'models' || (isCreateMode.value && !route.query.vendor),
)

function goBack() {
  if (fromModels.value) {
    void router.push({ name: 'llm-gateway-models' })
  } else {
    void router.push({
      name: 'llm-gateway-pool',
      params: { vendor: selectedVendor.value },
      query: { tab: 'models' },
    })
  }
}

watch(
  () => [route.name, route.params.modelId, route.query.vendor, route.query.preset],
  () => {
    void load()
  },
)

onMounted(() => {
  void load()
})
</script>

<template>
  <section class="space-y-4" data-testid="llm-gateway-model-editor-page">
    <DetailHero tone="gateway" :eyebrow="t('llmGateway.modelPage.eyebrow')" :title="isCreateMode ? t('llmGateway.modelPage.createTitle') : t('llmGateway.modelPage.editTitle', { name: displayName || modelId, })" :description="t('llmGateway.modelPage.subtitle')" :back-label="fromModels ? t('llmGateway.backToModels') : t('llmGateway.backToPool')" @back="goBack">
      <template #icon><HeroIcon :size="28" /></template>
      <template #actions>
        <button type="button" class="hero-primary"
          data-action="save-model"
          :disabled="saving || tagsLocked"
          @click="saveModel"
        >
          <Check class="size-4" aria-hidden="true" />
          {{ t('llmGateway.modelPage.saveBtn') }}
        </button>
      </template>
    </DetailHero>

    <form
      data-testid="pool-model-form"
      class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_315px]"
      @submit.prevent="saveModel"
    >
      <div class="space-y-3.5">
        <!-- Model Info Section -->
        <section class="studio-panel space-y-4 p-4">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="text-sm font-bold text-foreground">
                {{ t('llmGateway.modelPage.infoTitle') }}
              </h2>
              <p class="text-xs text-muted-foreground">
                {{ t('llmGateway.modelPage.infoSubtitle') }}
              </p>
            </div>
            <Badge variant="outline" class="text-xs text-studio-violet">
              {{ vendorInfo?.display_name || selectedVendor }}
            </Badge>
          </div>

          <!-- Preset Chips -->
          <p v-if="upstream === 'loading'" class="text-xs text-muted-foreground" data-upstream-loading>
            {{ t('llmGateway.modelModal.upstreamLoading') }}
          </p>
          <div v-else-if="modelChoices.length" class="space-y-1.5">
            <span class="block text-xs font-semibold text-muted-foreground">
              {{ t(Array.isArray(upstream) ? 'llmGateway.modelModal.upstreamLabel' : 'llmGateway.modelModal.presetLabel') }}
            </span>
            <p v-if="upstream === 'failed'" class="text-xs text-muted-foreground" data-upstream-fallback>
              {{ t('llmGateway.modelModal.upstreamFallback') }}
            </p>
            <div class="flex max-h-60 flex-wrap gap-1.5 overflow-y-auto">
              <button
                v-for="choice in modelChoices"
                :key="choice.model"
                type="button"
                :data-preset-model="choice.model"
                class="inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs transition-colors"
                :class="
                  modelId === choice.model
                    ? 'border-studio-violet bg-studio-violet/10 font-semibold text-studio-violet'
                    : 'border-border/80 bg-surface text-muted-foreground hover:border-studio-violet/60 hover:text-foreground'
                "
                @click="applyChoice(choice)"
              >
                <span class="font-medium text-foreground">{{ choice.display_name }}</span>
                <code class="font-mono text-[11px] opacity-80">{{ choice.model }}</code>
              </button>
            </div>
          </div>

          <div class="grid gap-3 sm:grid-cols-2">
            <label class="block space-y-1">
              <span class="text-xs font-semibold">Vendor</span>
              <select
                v-model="selectedVendor"
                data-model-field="vendor"
                :disabled="!isCreateMode"
                class="admin-input text-xs"
                @change="onVendorChange"
              >
                <option v-for="v in vendors" :key="v.vendor" :value="v.vendor">
                  {{ v.display_name }}
                </option>
              </select>
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Model ID *</span>
              <input
                v-model="modelId"
                data-testid="pool-model-id-input"
                data-model-field="model"
                class="admin-input font-mono text-xs"
                :placeholder="t('llmGateway.modelModal.modelPlaceholder')"
                maxlength="256"
                required
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Display name</span>
              <input
                v-model="displayName"
                data-testid="pool-model-name-input"
                data-model-field="name"
                class="admin-input text-xs"
                :placeholder="t('llmGateway.modelModal.displayNamePlaceholder')"
                maxlength="128"
              />
            </label>

          </div>

          <div class="h-px bg-border/60" />

          <div class="space-y-2">
            <h3 class="text-xs font-bold text-foreground">Capability Tags</h3>
            <div class="flex flex-wrap gap-1.5">
              <button
                v-for="tag in ALL_CAPABILITY_TAGS"
                :key="tag"
                type="button"
                :data-tag-option="tag"
                :data-tag="tag"
                class="rounded-lg border px-2.5 py-1 font-mono text-xs transition-colors"
                :class="
                  tags.includes(tag)
                    ? 'border-studio-violet bg-studio-violet/15 font-semibold text-studio-violet'
                    : 'border-border bg-surface text-muted-foreground hover:text-foreground'
                "
                @click="toggleTag(tag)"
              >
                {{ tag }}
              </button>
            </div>
            <div v-if="isCreateMode && !isPresetModel" class="space-y-2 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs" data-tags-warning>
              <p class="text-foreground">{{ t('llmGateway.modelPage.unknownPresetWarning') }}</p>
              <label class="flex items-center gap-2 text-muted-foreground">
                <input v-model="tagsConfirmed" type="checkbox" class="accent-primary" data-tags-confirm />
                {{ t('llmGateway.modelPage.unknownPresetConfirm') }}
              </label>
            </div>
          </div>
        </section>

        <!-- Execution Parameters Section -->
        <section class="studio-panel space-y-3.5 p-4">
          <h2 class="text-sm font-bold text-foreground">
            {{ t('llmGateway.modelPage.execParamsTitle') }}
          </h2>

          <div class="grid gap-3 sm:grid-cols-2">
            <label class="block space-y-1">
              <span class="text-xs font-semibold">Max Tokens</span>
              <input
                v-model="maxTokens"
                data-testid="pool-model-max-tokens-input"
                data-model-field="max"
                type="number"
                min="1"
                class="admin-input text-xs"
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Context Limit Tokens</span>
              <input
                v-model="contextLimitTokens"
                data-model-field="context"
                type="number"
                min="0"
                class="admin-input text-xs"
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Reasoning Effort</span>
              <select
                v-model="reasoningEffort"
                data-testid="pool-model-reasoning-select"
                data-model-field="reasoning"
                class="admin-input text-xs"
              >
                <option value="">None / Inherit</option>
                <option value="low">low</option>
                <option value="medium">medium</option>
                <option value="high">high</option>
              </select>
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Temperature (%)</span>
              <input
                v-model="temperaturePercent"
                data-testid="pool-model-temperature-input"
                data-model-field="temp"
                type="number"
                min="0"
                max="200"
                class="admin-input text-xs"
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">First-byte timeout (ms)</span>
              <input
                v-model="firstByteMs"
                data-testid="pool-model-first-byte-input"
                data-model-field="first_byte"
                type="number"
                min="1"
                class="admin-input text-xs"
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Idle timeout (ms)</span>
              <input
                v-model="idleMs"
                data-testid="pool-model-idle-input"
                data-model-field="idle"
                type="number"
                min="1"
                class="admin-input text-xs"
              />
            </label>

            <label class="block space-y-1">
              <span class="text-xs font-semibold">Max total time (ms)</span>
              <input
                v-model="maxTotalMs"
                data-testid="pool-model-max-total-input"
                data-model-field="max_total"
                type="number"
                min="1"
                class="admin-input text-xs"
              />
            </label>

          </div>
        </section>
      </div>

      <aside class="space-y-3.5">
        <section class="studio-panel overflow-hidden">
          <div class="border-b border-border/70 px-4 py-3">
            <h2 class="text-sm font-bold text-foreground">
              {{ t('llmGateway.modelPage.statusCardTitle') }}
            </h2>
          </div>

          <div class="space-y-3 p-4">
            <div class="flex items-center justify-between gap-2 rounded-xl border border-border/70 bg-surface/40 p-3">
              <div>
                <div class="text-xs font-bold text-foreground">Enabled</div>
                <div class="text-[11px] text-muted-foreground">
                  {{ t('llmGateway.modelModal.enabled') }}
                </div>
              </div>
              <button
                type="button"
                role="switch"
                data-action="toggle-model-draft"
                :aria-checked="enabled"
                class="relative h-6 w-11 shrink-0 rounded-full border transition-colors"
                :class="
                  enabled
                    ? 'border-studio-violet bg-studio-violet'
                    : 'border-border bg-muted'
                "
                @click="enabled = !enabled"
              >
                <span
                  class="block size-4 rounded-full bg-white transition-transform"
                  :class="enabled ? 'translate-x-5.5' : 'translate-x-0.5'"
                />
              </button>
            </div>

            <dl class="divide-y divide-border/60 text-xs">
              <div class="flex items-center justify-between py-2">
                <dt class="text-muted-foreground">Vendor</dt>
                <dd class="text-foreground">{{ vendorInfo?.display_name || selectedVendor }}</dd>
              </div>
              <div class="flex items-center justify-between py-2">
                <dt class="text-muted-foreground">Model ref</dt>
                <dd class="font-mono text-foreground">{{ existingModel?.model_ref ?? `${selectedVendor}/${modelId}` }}</dd>
              </div>
            </dl>

            <Button
              type="submit"
              size="sm"
              class="w-full"
              data-testid="pool-model-submit"
              :disabled="saving || tagsLocked"
            >
              <Check class="size-4" aria-hidden="true" />
              {{ t('llmGateway.modelPage.saveBtn') }}
            </Button>

            <Button
              v-if="!isCreateMode && existingModel"
              type="button"
              variant="outline"
              size="sm"
              class="w-full border-danger/30 text-danger hover:bg-danger/10"
              data-action="ask-delete-model"
              :disabled="saving"
              @click="deleteOpen = true"
            >
              <Trash2 class="size-4" aria-hidden="true" />
              {{ t('llmGateway.modelDelete.confirm') }}
            </Button>
          </div>
        </section>

        <div class="flex items-start gap-2.5 rounded-xl border border-studio-violet/25 bg-studio-violet/5 p-3.5 text-xs">
          <Info class="mt-0.5 size-4 shrink-0 text-studio-violet" aria-hidden="true" />
          <p class="text-muted-foreground">
            {{ t('llmGateway.modelModal.description') }}
          </p>
        </div>
      </aside>
    </form>

    <ConfirmDialog
      v-model="deleteOpen"
      :title="t('llmGateway.modelDelete.title')"
      :description="
        existingModel
          ? `${existingModel.display_name} (${existingModel.model_ref})`
          : ''
      "
      :confirm-label="t('llmGateway.modelDelete.confirm')"
      destructive
      @confirm="confirmDeleteModel"
    />
  </section>
</template>
