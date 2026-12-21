<script setup lang="ts">
import { onMounted, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import {
  providerDefaultsApi,
  type DefaultProviderType,
  type ServerProviderDefault,
} from '@/api/provider-defaults'
import ProviderSelect from '@/components/providers/ProviderSelect.vue'
import { useI18n } from '@/composables/useI18n'
import { templateCandidateProviders, type ProviderInstance } from '@/domain/admin'
import { providerTypeIcons } from '@/lib/providerTypeIcons'

/**
 * The provider each type uses when a Template leaves it unbound or an Agent has no Template.
 * A change applies to new sessions.
 */
const props = defineProps<{ providers: ProviderInstance[] }>()

const { t } = useI18n()
const items = ref<ServerProviderDefault[]>([])
const saving = ref<DefaultProviderType | null>(null)
const error = ref('')

async function load() {
  try {
    items.value = await providerDefaultsApi.list()
    error.value = ''
  } catch (cause) {
    error.value = formatApiError(cause)
  }
}

async function choose(item: ServerProviderDefault, key: string | null | undefined) {
  saving.value = item.type
  try {
    if (key) await providerDefaultsApi.set(item.type, key)
    else await providerDefaultsApi.clear(item.type)
    await load()
  } catch (cause) {
    error.value = formatApiError(cause)
  } finally {
    saving.value = null
  }
}

function candidates(type: DefaultProviderType) {
  return templateCandidateProviders(props.providers, type).filter(
    (provider) => provider.status !== 'disabled',
  )
}

onMounted(load)
</script>

<template>
  <section class="server-defaults" data-server-defaults>
    <header>
      <h2>{{ t('providerDefaults.title') }}</h2>
      <p>{{ t('providerDefaults.hint') }}</p>
    </header>
    <p v-if="error" class="server-defaults-error" role="alert">{{ error }}</p>
    <div class="server-defaults-grid">
      <label v-for="item in items" :key="item.type" :data-default-type="item.type">
        <span class="server-defaults-label">
          <component :is="providerTypeIcons[item.type]" :size="13" aria-hidden="true" />
          {{ item.type.toUpperCase() }}
        </span>
        <ProviderSelect
          :model-value="item.provider_key"
          :kind="item.type"
          :options="candidates(item.type)"
          value-key="id"
          :placeholder="
            item.config_default
              ? t('providerDefaults.fromConfig', { key: item.config_default })
              : t('providerDefaults.none')
          "
          placeholder-value=""
          :disabled="saving === item.type"
          :aria-label="item.type"
          @update:model-value="choose(item, $event)"
        />
      </label>
    </div>
  </section>
</template>

<style scoped>
.server-defaults {
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 14px 16px;
  background: var(--card);
}
.server-defaults header h2 {
  font-size: 14px;
  font-weight: 600;
}
.server-defaults header p {
  font-size: 12px;
  color: var(--muted-foreground);
  margin-top: 2px;
}
.server-defaults-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 10px;
  margin-top: 10px;
}
.server-defaults-grid label {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.server-defaults-label {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 11px;
  font-weight: 600;
  color: var(--muted-foreground);
}
.server-defaults-error {
  font-size: 12px;
  color: var(--destructive);
  margin-top: 6px;
}
</style>
