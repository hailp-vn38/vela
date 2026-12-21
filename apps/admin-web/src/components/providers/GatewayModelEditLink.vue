<script setup lang="ts">
import { ref, watch } from 'vue'
import { RouterLink } from 'vue-router'

import { llmGatewayApi } from '@/api/llm-gateway'
import { useI18n } from '@/composables/useI18n'

/** A `gateway:<model ref>` provider ref; the link opens the editor of its `llm_gateway_models` row. */
const props = defineProps<{ providerRef: string | null }>()
const { t } = useI18n()
const rowId = ref<number | null>(null)

watch(
  () => props.providerRef,
  async (providerRef) => {
    rowId.value = null
    if (!providerRef) return
    const modelRef = providerRef.replace(/^gateway:/, '')
    try {
      const { models } = await llmGatewayApi.listModels()
      rowId.value = models.find(model => model.model_ref === modelRef)?.id ?? null
    } catch {
      rowId.value = null
    }
  },
  { immediate: true },
)
</script>

<template>
  <RouterLink
    v-if="rowId !== null"
    :to="{ name: 'llm-gateway-model', params: { modelId: String(rowId) } }"
    class="text-xs font-medium text-primary underline-offset-2 hover:underline"
    data-gateway-model-edit
  >
    {{ t('providerSelect.editGatewayModel') }}
  </RouterLink>
</template>
