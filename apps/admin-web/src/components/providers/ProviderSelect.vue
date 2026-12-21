<script setup lang="ts">
import { computed } from 'vue'

import type { HealthEntry, HealthStatus } from '@/api/types/providers'
import { useProviderHealth } from '@/composables/useProviderHealth'
import { useI18n } from '@/composables/useI18n'

defineOptions({ inheritAttrs: false })

interface ProviderSelectOption {
  id?: string | number
  ref?: string | number
  name?: string
  label?: string
  adapter?: string
  kind?: string
  type?: string
  provider_type?: string
  model?: string
  tags?: unknown
  source?: string
  disabled?: boolean
  missing_tags?: unknown
}

const props = withDefaults(defineProps<{
  kind: string
  options: ProviderSelectOption[]
  valueKey: string
  placeholder?: string
  placeholderValue?: string | null
  disabled?: boolean
}>(), {
  placeholder: '',
  placeholderValue: null,
  disabled: false,
})

const modelValue = defineModel<string | null | undefined>({ default: null })
const { t, formatDateTime } = useI18n()
const { healthOf, isSelectable } = useProviderHealth()
const showInactive = defineModel<boolean>('showInactive', { default: false })

const normalizedOptions = computed(() => props.options
  .map((option) => {
    const rawValue = (option as Record<string, unknown>)[props.valueKey]
    if (typeof rawValue !== 'string' && typeof rawValue !== 'number') return null
    const value = String(rawValue)
    const label = optionLabel(option, value)
    const optionKind = option.kind ?? option.type ?? option.provider_type
    if (typeof optionKind === 'string' && optionKind !== props.kind) return null
    return { raw: option, value, label }
  })
  .filter((option): option is NonNullable<typeof option> => option !== null))

const visibleOptions = computed(() => {
  const selected = modelValue.value == null ? null : String(modelValue.value)
  const available = normalizedOptions.value.filter(({ raw, value }) => {
    const inactive = !isSelectable(value) || raw.disabled === true
    return !inactive || showInactive.value || selected === value
  })
  if (selected && !available.some((option) => option.value === selected)) {
    available.unshift({
      raw: {},
      value: selected,
      label: `${selected} (${t('providerSelect.unavailable')})`,
    })
  }
  return available
})

const selectedHealth = computed(() =>
  modelValue.value == null ? null : healthOf(String(modelValue.value)),
)
const selectedUnavailable = computed(() =>
  modelValue.value != null && (
    !isSelectable(String(modelValue.value)) || selectedHealth.value?.reason === 'disabled'
    || normalizedOptions.value.find((option) => option.value === String(modelValue.value))?.raw.disabled === true
  ),
)
const selectedLabel = computed(() => {
  const value = modelValue.value == null ? '' : String(modelValue.value)
  return normalizedOptions.value.find((option) => option.value === value)?.label ?? value
})

function optionLabel(option: ProviderSelectOption, value: string) {
  return `${baseOptionLabel(option, value)}${stateSuffix(option)}`
}

/** Why the option cannot be used as it is: switched off, or missing a tag the agent needs. */
function stateSuffix(option: ProviderSelectOption) {
  const missingTags = Array.isArray(option.missing_tags)
    ? option.missing_tags.filter((tag): tag is string => typeof tag === 'string')
    : []
  const reasons = [
    option.disabled === true ? t('providerSelect.disabledSuffix') : null,
    missingTags.length ? t('providerSelect.missingTags', { tags: missingTags.join(', ') }) : null,
  ].filter((reason): reason is string => reason !== null)
  return reasons.map(reason => ` · ${reason}`).join('')
}

function baseOptionLabel(option: ProviderSelectOption, value: string) {
  if (typeof option.label === 'string') return option.label
  const name = typeof option.name === 'string' ? option.name : value
  const model = typeof option.model === 'string' ? option.model : ''
  const modelPart = model && model !== name ? ` (${model})` : ''
  const tags = Array.isArray(option.tags)
    ? option.tags.filter((tag): tag is string => typeof tag === 'string')
    : []
  const tagsPart = tags.length ? ` [${tags.join(', ')}]` : ''
  const source = typeof option.source === 'string' ? option.source : null
  if (source) return `${name}${modelPart}${tagsPart} · ${source}`
  const adapter = typeof option.adapter === 'string' ? option.adapter : null
  return `${name}${modelPart}${tagsPart}${adapter && !name.includes(adapter) ? ` · ${adapter}` : ''}`
}

function healthStatus(key: string): HealthStatus {
  return healthOf(key)?.status ?? 'unknown'
}

function statusClass(status: HealthStatus) {
  return {
    up: 'text-emerald-700 dark:text-emerald-400',
    degraded: 'text-amber-700 dark:text-amber-400',
    down: 'text-destructive',
    unknown: 'text-muted-foreground',
  }[status]
}

function optionTitle(entry: HealthEntry | null) {
  const reason = entry ? t(`providerSelect.reason.${entry.reason}`) : t('providerSelect.status.unknown')
  const checked = entry?.checked_at
    ? t('providerSelect.checkedAt', { time: formatDateTime(new Date(entry.checked_at)) })
    : ''
  const latency = entry?.latency_ms != null
    ? t('providerSelect.latency', { latency: entry.latency_ms })
    : ''
  return [reason, checked, latency].filter(Boolean).join(' · ')
}
</script>

<template>
  <div class="grid gap-1.5">
    <select
      v-model="modelValue"
      v-bind="$attrs"
      :disabled="disabled"
      class="admin-input min-w-0"
    >
      <option v-if="placeholder" :value="placeholderValue">{{ placeholder }}</option>
      <option
        v-for="option in visibleOptions"
        :key="option.value"
        :value="option.value"
        :data-health="healthStatus(option.value)"
        :title="optionTitle(healthOf(option.value))"
        :disabled="!isSelectable(option.value) || option.raw.disabled === true"
        :class="statusClass(healthStatus(option.value))"
      >
        <template v-if="healthOf(option.value)">
          ● {{ t(`providerSelect.status.${healthStatus(option.value)}`) }} ·
        </template>
        <template v-else>● {{ t('providerSelect.status.unknown') }} ·</template>
        {{ option.label }}
      </option>
    </select>

    <p v-if="selectedUnavailable" role="alert" class="text-xs text-destructive">
      {{ t('providerSelect.downWarning', { name: selectedLabel }) }}
    </p>

    <label class="flex w-fit cursor-pointer items-center gap-2 text-xs text-muted-foreground">
      <input v-model="showInactive" type="checkbox" class="accent-primary" />
      {{ t('providerSelect.showInactive') }}
    </label>
  </div>
</template>
