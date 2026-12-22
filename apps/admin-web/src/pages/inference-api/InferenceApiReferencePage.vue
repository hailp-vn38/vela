<script setup lang="ts">
import { AlertTriangle } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'

import { formatApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiModel, InferenceApiStatus } from '@/api/types/inference-api'
import CopyButton from '@/components/admin/CopyButton.vue'
import PageHeader from '@/components/admin/PageHeader.vue'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { useI18n } from '@/composables/useI18n'
import { useErrorToast } from '@/composables/useNotify'

import InferenceApiTabs from './InferenceApiTabs.vue'
import { API_ERRORS, ENDPOINTS, ERROR_RESPONSE, endpointSnippet } from './inferenceApiReference'
import { QUICKSTART_LANGUAGES, type QuickstartLanguage } from './inferenceApiUi'

const LANGUAGE_LABELS: Record<QuickstartLanguage, string> = { curl: 'curl', python: 'Python', node: 'Node' }

const route = useRoute()
const { t } = useI18n()

const status = ref<InferenceApiStatus | null>(null)
const models = ref<InferenceApiModel[]>([])
const errorMessage = ref('')
useErrorToast(() => errorMessage.value, { retry: () => load() })

const language = ref<QuickstartLanguage>('curl')
const baseUrl = computed(() => `${window.location.origin}${status.value?.base_path ?? '/v1'}`)
const sampleModel = computed(() => {
  const model = models.value.find((item) => item.alias) ?? models.value[0]
  return model ? (model.alias ?? model.model_id) : '<model-id>'
})
const endpoint = computed(() => ENDPOINTS.find((item) => item.id === route.query.endpoint) ?? ENDPOINTS[0]!)
const snippet = computed(() => endpointSnippet(endpoint.value.id, language.value, baseUrl.value, sampleModel.value))

/** The reference reads without the server's answer; only the base path and sample model come from it. */
async function load() {
  errorMessage.value = ''
  try {
    const [statusRes, modelsRes] = await Promise.all([inferenceApi.status(), inferenceApi.listModels()])
    status.value = statusRes.status
    models.value = modelsRes.models
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  }
}

function methodClass(method: 'GET' | 'POST'): string {
  return method === 'GET'
    ? 'border-success/30 bg-success/10 text-success'
    : 'border-studio-violet/30 bg-studio-violet/10 text-studio-violet'
}

onMounted(() => {
  void load()
})
</script>

<template>
  <section class="space-y-4" data-testid="inference-api-reference-page">
    <PageHeader :eyebrow="t('inferenceApi.title')" :title="t('inferenceApi.docs.title')" :description="t('inferenceApi.docs.intro')" />

    <InferenceApiTabs />

    <div
      v-if="status && !status.enabled"
      data-testid="inference-api-disabled-banner"
      class="flex items-start gap-2.5 rounded-2xl border border-warning/40 bg-warning/10 p-4"
    >
      <AlertTriangle class="mt-0.5 size-4 shrink-0 text-warning" aria-hidden="true" />
      <div>
        <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.banner.disabledTitle') }}</p>
        <p class="text-xs text-muted-foreground">{{ t('inferenceApi.banner.disabledDesc') }}</p>
        <RouterLink to="/system/settings" class="text-xs font-semibold text-foreground underline underline-offset-2">{{ t('inferenceApi.banner.openSettings') }}</RouterLink>
      </div>
    </div>

    <section class="studio-panel grid gap-4 p-4 md:grid-cols-2">
      <div class="min-w-0 space-y-2">
        <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.connection.baseUrl') }}</h2>
        <div class="flex items-center gap-2">
          <code data-testid="inference-api-base-url" class="min-w-0 flex-1 truncate rounded-md border border-border/70 bg-surface px-2 py-1.5 font-mono text-xs text-foreground">{{ baseUrl }}</code>
          <CopyButton :value="baseUrl" />
        </div>
      </div>
      <div class="space-y-2">
        <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.auth.title') }}</h2>
        <p class="text-xs text-muted-foreground">
          {{ t('inferenceApi.connection.auth') }} {{ t('inferenceApi.docs.auth.env') }}
          <RouterLink :to="{ name: 'inference-api-keys' }" class="font-semibold text-foreground underline underline-offset-2">{{ t('inferenceApi.docs.auth.keys') }}</RouterLink>
        </p>
      </div>
    </section>

    <div class="grid gap-4 lg:grid-cols-[260px_minmax(0,1fr)] lg:items-start">
      <nav class="studio-panel p-2" :aria-label="t('inferenceApi.docs.endpoints')">
        <RouterLink
          v-for="item in ENDPOINTS"
          :key="item.id"
          :to="{ query: { endpoint: item.id } }"
          :data-endpoint="item.id"
          :aria-current="item.id === endpoint.id ? 'true' : undefined"
          class="block rounded-lg px-3 py-2 transition-colors hover:bg-muted/60 focus-visible:outline-2 focus-visible:outline-ring"
          :class="{ 'bg-muted': item.id === endpoint.id }"
        >
          <span class="block text-sm font-medium text-foreground">{{ t(item.title) }}</span>
          <span class="mt-1 flex items-center gap-1.5">
            <span class="rounded border px-1 font-mono text-[10px] font-bold" :class="methodClass(item.method)">{{ item.method }}</span>
            <code class="truncate font-mono text-[11px] text-muted-foreground">{{ item.path }}</code>
          </span>
        </RouterLink>
      </nav>

      <article class="studio-panel min-w-0 space-y-5 p-4" :data-endpoint-detail="endpoint.id">
        <header class="space-y-1.5">
          <h2 class="text-base font-bold text-foreground">{{ t(endpoint.title) }}</h2>
          <p class="flex flex-wrap items-center gap-2">
            <span class="rounded border px-1.5 py-0.5 font-mono text-[11px] font-bold" :class="methodClass(endpoint.method)">{{ endpoint.method }}</span>
            <code class="break-all font-mono text-xs text-foreground">{{ baseUrl }}{{ endpoint.path }}</code>
          </p>
          <p class="text-sm text-muted-foreground">{{ t(endpoint.desc) }}</p>
        </header>

        <section class="space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h3 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.example') }}</h3>
            <div class="flex items-center gap-2">
              <Tabs v-model="language">
                <TabsList>
                  <TabsTrigger v-for="item in QUICKSTART_LANGUAGES" :key="item" :value="item" class="text-xs">{{ LANGUAGE_LABELS[item] }}</TabsTrigger>
                </TabsList>
              </Tabs>
              <CopyButton :value="snippet" />
            </div>
          </div>
          <pre data-snippet class="overflow-auto rounded-lg bg-surface p-3 font-mono text-xs leading-relaxed text-foreground">{{ snippet }}</pre>
          <p v-if="sampleModel === '<model-id>'" class="text-xs text-muted-foreground">{{ t('inferenceApi.docs.noModel') }}</p>
        </section>

        <section v-if="endpoint.params.length" class="space-y-2">
          <h3 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.params') }}</h3>
          <dl class="divide-y divide-border/60 rounded-lg border border-border/70">
            <div v-for="param in endpoint.params" :key="param.name" class="grid gap-1 px-3 py-2.5 sm:grid-cols-[210px_minmax(0,1fr)] sm:gap-3">
              <dt class="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                <code class="font-mono text-xs font-semibold text-foreground">{{ param.name }}</code>
                <span class="text-[11px] text-muted-foreground">{{ param.type }}</span>
                <span v-if="param.required" class="text-[11px] font-semibold text-danger">{{ t('inferenceApi.docs.required') }}</span>
              </dt>
              <dd class="text-xs text-muted-foreground">{{ t(param.desc) }}</dd>
            </div>
          </dl>
        </section>

        <section class="space-y-2">
          <h3 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.response') }}</h3>
          <pre class="overflow-auto rounded-lg bg-surface p-3 font-mono text-xs leading-relaxed text-foreground">{{ endpoint.response }}</pre>
        </section>

        <section v-if="endpoint.notes.length" class="space-y-2">
          <h3 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.notes') }}</h3>
          <ul class="list-disc space-y-1 pl-5 text-xs text-muted-foreground">
            <li v-for="note in endpoint.notes" :key="note">{{ t(note) }}</li>
          </ul>
        </section>
      </article>
    </div>

    <section class="studio-panel space-y-3 p-4" data-testid="inference-api-errors">
      <div>
        <h2 class="text-sm font-bold text-foreground">{{ t('inferenceApi.docs.errors') }}</h2>
        <p class="text-xs text-muted-foreground">{{ t('inferenceApi.docs.errorsDesc') }}</p>
      </div>
      <div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_340px] lg:items-start">
        <dl class="divide-y divide-border/60 rounded-lg border border-border/70">
          <div v-for="error in API_ERRORS" :key="error.code" class="grid gap-1 px-3 py-2 sm:grid-cols-[210px_minmax(0,1fr)] sm:gap-3">
            <dt class="font-mono text-xs text-foreground"><span class="font-bold">{{ error.status }}</span> {{ error.code }}</dt>
            <dd class="text-xs text-muted-foreground">{{ t(error.desc) }}</dd>
          </div>
        </dl>
        <pre class="overflow-auto rounded-lg bg-surface p-3 font-mono text-xs leading-relaxed text-foreground">{{ ERROR_RESPONSE }}</pre>
      </div>
    </section>
  </section>
</template>
