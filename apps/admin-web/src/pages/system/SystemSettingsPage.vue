<script setup lang="ts">
import { Plus, Power, RefreshCcw, X } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'

import { isApiError } from '@/api/errors'
import {
  systemSettingsApi,
  type PushPasswords,
  type SettingsSection,
  type StoredPassword,
  type SystemSettings,
  type SystemSettingsValues,
} from '@/api/system-settings'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import SettingsNumber from '@/components/system/SettingsNumber.vue'
import SettingsSectionCard from '@/components/system/SettingsSectionCard.vue'
import SettingsToggle from '@/components/system/SettingsToggle.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { notify, reportConnectionRestored } from '@/composables/useNotify'
import type { MessageKey } from '@/i18n/messages'

const { t } = useI18n()

const SECTIONS: { id: SettingsSection; title: MessageKey; description: MessageKey; live: boolean }[] = [
  { id: 'features', title: 'system.settings.features', description: 'system.settings.featuresDesc', live: false },
  { id: 'conversation', title: 'system.settings.conversation', description: 'system.settings.conversationDesc', live: true },
  { id: 'speaker', title: 'system.settings.speaker', description: 'system.settings.speakerDesc', live: true },
  { id: 'device_enrollment', title: 'system.settings.enrollment', description: 'system.settings.enrollmentDesc', live: true },
  { id: 'device_push', title: 'system.settings.push', description: 'system.settings.pushDesc', live: false },
  { id: 'browser', title: 'system.settings.browser', description: 'system.settings.browserDesc', live: false },
  { id: 'history', title: 'system.settings.history', description: 'system.settings.historyDesc', live: false },
]
const FEATURES: { key: keyof SystemSettingsValues['features']; label: MessageKey; hint: MessageKey }[] = [
  { key: 'inference_api', label: 'system.settings.inferenceApi', hint: 'system.settings.inferenceApiHint' },
  { key: 'vision', label: 'system.settings.vision', hint: 'system.settings.visionHint' },
  { key: 'system_mcp', label: 'system.settings.systemMcp', hint: 'system.settings.systemMcpHint' },
  { key: 'memory', label: 'system.settings.memory', hint: 'system.settings.memoryHint' },
  { key: 'wiki', label: 'system.settings.wiki', hint: 'system.settings.wikiHint' },
  { key: 'orchestrator', label: 'system.settings.orchestrator', hint: 'system.settings.orchestratorHint' },
]
const DELIVERIES = ['llm_then_tts', 'direct_tts', 'silent'] as const

const saved = ref<SystemSettings>()
const draft = ref<SystemSettingsValues>()
const passwords = reactive({ broker_password: '', client_password: '' })
const loading = ref(false)
const loadError = ref('')
const saving = ref<SettingsSection>()
const confirmRestart = ref(false)
const restarting = ref(false)
const restartError = ref('')
let left = false
const errors = reactive<Partial<Record<SettingsSection, string>>>({})

const copy = <T,>(value: T): T => JSON.parse(JSON.stringify(value)) as T

const dirty = computed(() => {
  const result = {} as Record<SettingsSection, boolean>
  for (const { id } of SECTIONS) {
    result[id] = JSON.stringify(draft.value?.[id]) !== JSON.stringify(saved.value?.settings[id])
      || (id === 'device_push' && !!(passwords.broker_password || passwords.client_password))
  }
  return result
})

function sectionNames(ids: SettingsSection[] | undefined) {
  return SECTIONS.filter(({ id }) => ids?.includes(id)).map(({ title }) => t(title)).join(', ')
}

function message(error: unknown) {
  if (!isApiError(error)) return t('system.settings.error', { code: 'connection_failed' })
  switch (error.code) {
    case 'settings_invalid': return t('system.settings.invalid', { reason: error.detail ?? error.code })
    case 'revision_conflict': return t('system.settings.conflict')
    case 'credential_storage_unavailable': return t('system.settings.sealFailed')
    case 'enrollment_prompt_unavailable': return t('system.settings.promptUnavailable')
    default: return t('system.settings.error', { code: error.code })
  }
}

function discard(section: SettingsSection) {
  if (!saved.value || !draft.value) return
  draft.value = { ...draft.value, [section]: copy(saved.value.settings[section]) }
  if (section === 'device_push') passwords.broker_password = passwords.client_password = ''
  delete errors[section]
}

async function load() {
  loading.value = true
  loadError.value = ''
  try {
    saved.value = await systemSettingsApi.get()
    draft.value = copy(saved.value.settings)
    for (const { id } of SECTIONS) discard(id)
  } catch (error) {
    loadError.value = message(error)
  } finally {
    loading.value = false
  }
}

async function save(section: SettingsSection) {
  if (!saved.value || !draft.value || saving.value) return
  saving.value = section
  delete errors[section]
  const newPasswords: PushPasswords = {}
  if (section === 'device_push') {
    if (passwords.broker_password) newPasswords.broker_password = passwords.broker_password
    if (passwords.client_password) newPasswords.client_password = passwords.client_password
  }
  try {
    // Only this section is refreshed: edits waiting in the others stay.
    saved.value = await systemSettingsApi.save(section, draft.value[section], saved.value.revision, newPasswords)
    discard(section)
  } catch (error) {
    if (isApiError(error) && error.code === 'revision_conflict') await load()
    errors[section] = message(error)
  } finally {
    saving.value = undefined
  }
}

/** Longer than the default shutdown grace plus a start that loads models. */
const RESTART_ATTEMPTS = 120

async function restart() {
  if (!saved.value || restarting.value) return
  restarting.value = true
  restartError.value = ''
  const before = saved.value.boot_id
  try {
    await systemSettingsApi.restart()
    for (let attempt = 0; attempt < RESTART_ATTEMPTS && !left; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 1000))
      const now = await systemSettingsApi.bootId()
      if (!now || now === before) continue
      reportConnectionRestored()
      // Unsaved edits stay: only what the server reports is refreshed.
      saved.value = await systemSettingsApi.get()
      notify.success(t('system.settings.restarted'))
      return
    }
    if (!left) restartError.value = t('system.settings.restartTimeout')
  } catch (error) {
    restartError.value = message(error)
  } finally {
    restarting.value = false
  }
}

function passwordHint(password: StoredPassword | undefined) {
  if (password?.from_environment) return t('system.settings.passwordEnv')
  return t(password?.set ? 'system.settings.passwordKept' : 'system.settings.passwordMissing')
}

onMounted(load)
onBeforeUnmount(() => { left = true })
</script>

<template>
  <section class="system-detail" data-testid="system-settings-page">
    <SystemPageHeader number="06" :eyebrow="t('system.settings.eyebrow')" :title="t('system.settings.title')" :description="t('system.settings.description')">
      <template #actions>
        <div class="sys-actions">
          <button type="button" class="sys-button" :disabled="!saved || !!saving || restarting" data-testid="settings-restart-button" @click="confirmRestart = true">
            <Power class="size-3.5" aria-hidden="true" />{{ t(restarting ? 'system.settings.restarting' : 'system.settings.restartNow') }}
          </button>
          <button type="button" class="sys-button" :disabled="loading || !!saving || restarting" @click="load">
            <RefreshCcw class="size-3.5" aria-hidden="true" />{{ t('system.refresh') }}
          </button>
        </div>
      </template>
    </SystemPageHeader>

    <p v-if="loadError" role="alert" class="sys-alert">{{ loadError }}</p>
    <p v-if="restartError" role="alert" class="sys-alert" data-testid="settings-restart-error">{{ restartError }}</p>
    <p v-if="restarting" role="status" class="settings-restart">{{ t('system.settings.restartingHint') }}</p>
    <p v-if="saved?.rejected_sections.length" role="alert" class="sys-alert" data-testid="settings-rejected">{{ t('system.settings.rejected', { sections: sectionNames(saved.rejected_sections) }) }}</p>
    <p v-if="saved?.restart_sections.length && !restarting" role="status" class="settings-restart" data-testid="settings-restart">{{ t('system.settings.restartNeeded', { sections: sectionNames(saved.restart_sections) }) }} <button type="button" class="sys-button" :disabled="!!saving" @click="confirmRestart = true"><Power class="size-3.5" aria-hidden="true" />{{ t('system.settings.restartNow') }}</button></p>
    <p v-if="loading && !draft" role="status" class="sys-loading">{{ t('common.loading') }}</p>

    <template v-if="draft">
      <SettingsSectionCard
        v-for="section in SECTIONS" :id="section.id" :key="section.id" :title="t(section.title)" :description="t(section.description)"
        :live="section.live" :dirty="dirty[section.id]" :saving="saving === section.id || restarting" :error="errors[section.id]"
        @save="save(section.id)" @discard="discard(section.id)"
      >
        <template v-if="section.id === 'features'">
          <SettingsToggle v-for="feature in FEATURES" :key="feature.key" v-model="draft.features[feature.key]" :data-feature="feature.key" :label="t(feature.label)" :hint="t(feature.hint)" />
        </template>

        <template v-else-if="section.id === 'conversation'">
          <div class="sys-form-grid">
            <SettingsNumber v-model="draft.conversation.max_history_messages" :label="t('system.settings.maxHistory')" :min="1" :max="500" />
            <SettingsNumber v-model="draft.conversation.max_tool_result_chars" :label="t('system.settings.maxResultChars')" :min="256" :max="100000" />
            <SettingsNumber v-model="draft.conversation.max_calls_per_round" :label="t('system.settings.callsPerRound')" :min="1" :max="32" />
            <SettingsNumber v-model="draft.conversation.max_rounds_per_turn" :label="t('system.settings.roundsPerTurn')" :min="1" :max="8" />
            <SettingsNumber v-model="draft.conversation.tool_execution_budget_ms" :label="t('system.settings.toolBudget')" :min="0.001" :max="120" step="any" :scale="1000" />
            <label class="sys-field"><span>{{ t('system.settings.resultDelivery') }}</span>
              <select v-model="draft.conversation.result_delivery" class="admin-input">
                <option v-for="delivery in DELIVERIES" :key="delivery" :value="delivery">{{ t(`system.settings.delivery.${delivery}`) }}</option>
              </select>
            </label>
          </div>
          <div class="settings-policies">
            <div class="sys-small-heading"><h3>{{ t('system.settings.toolPolicy') }}</h3><p>{{ t('system.settings.toolPolicyHint') }}</p></div>
            <div v-for="(policy, index) in draft.conversation.tool_policy" :key="index" class="settings-policy">
              <input v-model.trim="policy.name" class="admin-input" required :aria-label="t('system.settings.toolName')" :placeholder="t('system.settings.toolName')" />
              <select v-model="policy.result_delivery" class="admin-input" :aria-label="t('system.settings.resultDelivery')">
                <option v-for="delivery in DELIVERIES" :key="delivery" :value="delivery">{{ t(`system.settings.delivery.${delivery}`) }}</option>
              </select>
              <Button type="button" variant="ghost" size="sm" :aria-label="t('system.settings.removeTool')" @click="draft.conversation.tool_policy.splice(index, 1)"><X class="size-4" aria-hidden="true" /></Button>
            </div>
            <Button type="button" variant="outline" size="sm" @click="draft.conversation.tool_policy.push({ name: '', result_delivery: 'direct_tts' })"><Plus class="size-3.5" aria-hidden="true" />{{ t('system.settings.addTool') }}</Button>
          </div>
        </template>

        <div v-else-if="section.id === 'speaker'" class="sys-form-grid">
          <SettingsNumber v-model="draft.speaker.similarity_threshold" :label="t('system.settings.threshold')" :min="0.01" :max="1" :step="0.01" :hint="t('system.settings.thresholdHint')" />
          <SettingsNumber v-model="draft.speaker.min_speech_ms" :label="t('system.settings.minSpeech')" :min="0.25" :max="60" step="any" :scale="1000" />
          <SettingsNumber v-model="draft.speaker.min_clip_ms" :label="t('system.settings.minClip')" :min="0.5" :max="60" step="any" :scale="1000" />
          <SettingsNumber v-model="draft.speaker.max_clip_ms" :label="t('system.settings.maxClip')" :min="0.5" :max="60" step="any" :scale="1000" />
        </div>

        <template v-else-if="section.id === 'device_enrollment'">
          <SettingsToggle v-model="draft.device_enrollment.enabled" :label="t('system.settings.enrollmentEnabled')" />
          <div class="sys-form-grid">
            <label class="sys-field"><span>{{ t('system.settings.transport') }}</span>
              <select v-model="draft.device_enrollment.transport" class="admin-input">
                <option value="websocket">{{ t('system.settings.transport.websocket') }}</option>
                <option value="ota">{{ t('system.settings.transport.ota') }}</option>
              </select>
            </label>
            <SettingsNumber v-model="draft.device_enrollment.code_ttl_seconds" :label="t('system.settings.codeTtl')" :min="1" :max="60" step="any" :scale="60" />
          </div>
        </template>

        <template v-else-if="section.id === 'device_push'">
          <SettingsToggle v-model="draft.device_push.enabled" :label="t('system.settings.pushEnabled')" />
          <div class="sys-form-grid">
            <label class="sys-field"><span>{{ t('system.settings.brokerUrl') }}</span>
              <input v-model="draft.device_push.broker_url" class="admin-input" placeholder="mqtts://broker.example.com:8883" :required="draft.device_push.enabled" />
            </label>
            <label class="sys-field"><span>{{ t('system.settings.pushEndpoint') }}</span>
              <input v-model="draft.device_push.endpoint" class="admin-input" placeholder="push.example.com:8883" :required="draft.device_push.enabled" />
            </label>
            <label class="sys-field"><span>{{ t('system.settings.brokerUsername') }}</span>
              <input v-model="draft.device_push.broker_username" class="admin-input" autocomplete="off" :required="draft.device_push.enabled" />
            </label>
            <label class="sys-field"><span>{{ t('system.settings.brokerPassword') }}</span>
              <input v-model="passwords.broker_password" type="password" class="admin-input" autocomplete="new-password" :disabled="saved?.broker_password.from_environment" />
              <small>{{ passwordHint(saved?.broker_password) }}</small>
            </label>
            <label class="sys-field"><span>{{ t('system.settings.clientUsername') }}</span>
              <input v-model="draft.device_push.client_username" class="admin-input" autocomplete="off" :required="draft.device_push.enabled" />
            </label>
            <label class="sys-field"><span>{{ t('system.settings.clientPassword') }}</span>
              <input v-model="passwords.client_password" type="password" class="admin-input" autocomplete="new-password" :disabled="saved?.client_password.from_environment" />
              <small>{{ passwordHint(saved?.client_password) }}</small>
            </label>
            <label class="sys-field"><span>{{ t('system.settings.webEndpoint') }}</span>
              <input v-model="draft.device_push.web_endpoint" class="admin-input" :required="draft.device_push.enabled" />
              <small>{{ t('system.settings.webEndpointHint') }}</small>
            </label>
            <SettingsNumber v-model="draft.device_push.presence_interval_seconds" :label="t('system.settings.presence')" :min="0" :max="86400" :hint="t('system.settings.presenceHint')" />
            <SettingsNumber v-model="draft.device_push.keepalive_seconds" :label="t('system.settings.keepalive')" :min="10" :max="3600" />
          </div>
        </template>

        <div v-else-if="section.id === 'browser'" class="sys-form-grid">
          <label class="sys-field"><span>{{ t('system.settings.browserCrawl') }}</span><input v-model="draft.browser.crawl" type="url" class="admin-input" placeholder="http://127.0.0.1:9222" /></label>
          <label class="sys-field"><span>{{ t('system.settings.browserSiteAuth') }}</span><input v-model="draft.browser.site_auth" type="url" class="admin-input" placeholder="http://127.0.0.1:9223" /></label>
          <label class="sys-field"><span>{{ t('system.settings.browserNews') }}</span><input v-model="draft.browser.news" type="url" class="admin-input" placeholder="http://127.0.0.1:9225" /></label>
        </div>

        <template v-else>
          <SettingsToggle v-model="draft.history.enabled" :label="t('system.settings.historyEnabled')" />
          <div class="sys-form-grid"><SettingsNumber v-model="draft.history.retention_days" :label="t('system.settings.retention')" :min="1" :max="365" /></div>
        </template>
      </SettingsSectionCard>
    </template>
    <ConfirmDialog
      v-model="confirmRestart" tone="danger" :title="t('system.settings.restartTitle')" :description="t('system.settings.restartBody')"
      :confirm-label="t('system.settings.restartNow')" @confirm="restart"
    />
  </section>
</template>

<style>
.settings-when { margin-left: auto; flex-shrink: 0; padding: 4px 9px; border: 1px solid var(--border); border-radius: 20px; font-size: 11px; color: var(--muted-foreground); }
.settings-when[data-live='true'] { color: var(--sys-accent); }
.settings-fields { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
.settings-restart { padding: 12px 16px; border: 1px solid var(--border); border-left: 3px solid var(--sys-accent); border-radius: 8px; background: var(--card); font-size: 12px; line-height: 1.7; }
.settings-policies { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; }
.settings-policy { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto; gap: 8px; width: 100%; }
@media (max-width: 767px) {
  .settings-when { margin-left: 0; }
  [data-settings-section] .sys-panel-header { flex-wrap: wrap; }
}
</style>
