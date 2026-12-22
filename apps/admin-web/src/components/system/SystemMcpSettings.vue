<script setup lang="ts">
import {
  AlertTriangle,
  Check,
  RefreshCcw,
  Save,
  X,
} from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { systemMcpApi, type ChangeRequest, type SystemMcpSettings, type SystemMcpGrants } from '@/api/systemMcp'
import { isApiError } from '@/api/errors'
import { useI18n } from '@/composables/useI18n'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'

const { t, formatDateTime } = useI18n()

const settings = ref<SystemMcpSettings>()
const requests = ref<ChangeRequest[]>([])
const error = ref('')
const busy = ref(false)
const selected = ref<ChangeRequest>()
const confirmOpen = ref(false)

const grantKeys: (keyof SystemMcpGrants)[] = [
  'system_read',
  'mcp_read',
  'mcp_discover',
  'mcp_manage_request',
]

const grantScopeLabel: Record<keyof SystemMcpGrants, string> = {
  system_read: 'system:read',
  mcp_read: 'mcp:read',
  mcp_discover: 'mcp:discover',
  mcp_manage_request: 'mcp:manage:request',
}

const grantTools: Record<keyof SystemMcpGrants, string[]> = {
  system_read: ['system_get_status', 'system_get_resources', 'system_get_logs'],
  mcp_read: ['mcp_list_servers', 'mcp_get_server', 'mcp_list_tools', 'mcp_get_agent_bindings'],
  mcp_discover: ['mcp_discover_tools'],
  mcp_manage_request: [
    'mcp_request_server_change',
    'mcp_request_agent_binding_change',
    'mcp_request_tool_review',
  ],
}

const activeGrantsCount = computed(() => {
  if (!settings.value) return 0
  return grantKeys.filter((key) => settings.value?.grants[key]).length
})

const pendingRequestsCount = computed(
  () => requests.value.filter((item) => item.status === 'pending').length,
)

function statusBadgeVariant(
  status: ChangeRequest['status'],
): 'default' | 'secondary' | 'outline' | 'success' | 'danger' {
  if (status === 'applied') return 'success'
  if (status === 'failed' || status === 'rejected') return 'danger'
  if (status === 'pending' || status === 'claimed') return 'default'
  return 'secondary'
}

function failure(e: unknown) {
  error.value = isApiError(e) ? e.code : 'connection_failed'
}

async function load() {
  busy.value = true
  error.value = ''
  try {
    const [saved, proposals] = await Promise.all([
      systemMcpApi.settings(),
      systemMcpApi.requests(),
    ])
    settings.value = saved
    requests.value = proposals
  } catch (e) {
    failure(e)
  } finally {
    busy.value = false
  }
}

async function save() {
  if (!settings.value) return
  busy.value = true
  error.value = ''
  try {
    settings.value = await systemMcpApi.save(settings.value.grants, settings.value.revision)
  } catch (e) {
    await load()
    failure(e)
  } finally {
    busy.value = false
  }
}

function select(request: ChangeRequest) {
  selected.value = request
  confirmOpen.value = true
}

async function decide(request: ChangeRequest, confirm: boolean) {
  busy.value = true
  error.value = ''
  try {
    const updated = await (confirm
      ? systemMcpApi.confirm(request.id)
      : systemMcpApi.reject(request.id))
    requests.value = requests.value.map((item) => (item.id === updated.id ? updated : item))
  } catch (e) {
    await load()
    failure(e)
  } finally {
    busy.value = false
  }
}

onMounted(load)
</script>

<template>
  <div class="mcp-settings">
    <p v-if="error" role="alert" class="sys-alert">{{ t('assistant.error') }}: {{ error }}</p>
    <p v-if="settings && !settings.enabled" class="mcp-off"><AlertTriangle class="size-4" aria-hidden="true" />{{ t('systemMcp.disabled') }}</p>

    <div class="mcp-layout">
      <section class="sys-panel" aria-labelledby="mcp-grants-heading">
        <header class="sys-panel-header">
          <div><h2 id="mcp-grants-heading">{{ t('system.detail.mcpGrants') }}</h2><p>{{ t('systemMcp.description') }}</p></div>
          <Badge v-if="settings" variant="outline" class="mcp-count">{{ activeGrantsCount }} / {{ grantKeys.length }}</Badge>
        </header>
        <form v-if="settings" @submit.prevent="save">
          <label v-for="key in grantKeys" :key="key" class="mcp-grant" :data-disabled="busy || !settings.enabled">
            <div>
              <span class="mcp-grant-title">{{ t(`systemMcp.${key}`) }}<code>{{ grantScopeLabel[key] }}</code></span>
              <span class="mcp-tools"><code v-for="toolName in grantTools[key]" :key="toolName">{{ toolName }}</code></span>
            </div>
            <input v-model="settings.grants[key]" type="checkbox" class="sys-toggle-input" :disabled="busy || !settings.enabled" />
          </label>
          <footer class="mcp-footer">
            <p>{{ t('systemMcp.reconnect') }}</p>
            <Button type="submit" class="sys-primary" :disabled="busy || !settings.enabled"><Save class="size-3.5" aria-hidden="true" />{{ t('common.save') }}</Button>
          </footer>
        </form>
        <p v-else-if="busy" role="status" class="sys-loading">{{ t('common.loading') }}</p>
      </section>

      <section class="sys-panel" aria-labelledby="mcp-requests-heading">
        <header class="sys-panel-header">
          <div><h2 id="mcp-requests-heading">{{ t('systemMcp.requests') }}</h2><p>{{ t('system.detail.mcpRequestsDescription') }}</p></div>
          <Badge v-if="pendingRequestsCount" class="mcp-count">{{ pendingRequestsCount }} {{ t('systemMcp.status.pending') }}</Badge>
          <button type="button" class="sys-back mcp-refresh" :disabled="busy" :aria-label="t('common.refresh')" :title="t('common.refresh')" @click="load">
            <RefreshCcw :class="['size-4', busy && 'animate-spin']" aria-hidden="true" />
          </button>
        </header>
        <p v-if="!requests.length" class="sys-loading">{{ t('systemMcp.empty') }}</p>
        <article v-for="request in requests" :key="request.id" class="mcp-request" :data-status="request.status">
          <header><code>{{ request.command.tool }}</code><Badge :variant="statusBadgeVariant(request.status)">{{ t(`systemMcp.status.${request.status}`) }}</Badge></header>
          <dl>
            <div><dt>{{ t('systemMcp.target') }}</dt><dd>{{ request.command.server_key }}<template v-if="'agent_key' in request.command"> / {{ request.command.agent_key }}</template><template v-if="'tool_name' in request.command"> / {{ request.command.tool_name }}</template></dd></div>
            <div><dt>{{ t('systemMcp.effect') }}</dt><dd><template v-if="'enabled' in request.command">{{ request.command.enabled ? t('systemMcp.enabled') : t('systemMcp.off') }}</template><template v-else>{{ t('systemMcp.allow') }}: {{ request.command.allow }}; {{ t('systemMcp.sensitive') }}: {{ request.command.sensitive }}</template></dd></div>
            <div><dt>{{ t('systemMcp.revision') }}</dt><dd>{{ 'expected_agent_revision' in request.command ? request.command.expected_agent_revision : request.command.expected_revision }}<template v-if="'observed_revision' in request.command">; {{ t('systemMcp.observation') }}: {{ request.command.observed_revision }}; {{ request.command.fingerprint }}</template></dd></div>
            <div><dt>{{ t('systemMcp.expires') }}</dt><dd>{{ formatDateTime(new Date(request.expires_at * 1000)) }}</dd></div>
          </dl>
          <div v-if="request.status === 'pending'" class="sys-actions">
            <Button size="sm" :disabled="busy" @click="select(request)"><Check class="size-4" /><span>{{ t('common.confirm') }}</span></Button>
            <Button size="sm" variant="outline" :disabled="busy" @click="decide(request, false)"><X class="size-4" /><span>{{ t('systemMcp.reject') }}</span></Button>
          </div>
        </article>
      </section>
    </div>
  </div>
  <ConfirmDialog
    v-model="confirmOpen"
    :title="t('systemMcp.confirmTitle')"
    :description="t('systemMcp.confirmDescription')"
    @confirm="selected && decide(selected, true)"
  />
</template>

<style scoped>
.mcp-settings { display: flex; flex-direction: column; gap: 16px; }
.mcp-layout { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 20px; align-items: start; }
.mcp-off { display: flex; gap: 10px; padding: 11px 14px; border: 1px solid color-mix(in oklab, var(--warning) 45%, var(--border)); border-radius: 9px; background: color-mix(in oklab, var(--warning) 9%, var(--card)); font-size: 13px; line-height: 1.6; color: var(--warning-foreground); }
.mcp-off svg { flex-shrink: 0; margin-top: 2px; }
.mcp-count { flex-shrink: 0; }
.sys-panel-header > div { flex: 1; }
.mcp-refresh { margin-block: -4px; }
.mcp-grant { display: flex; align-items: center; justify-content: space-between; gap: 24px; padding: 16px 24px; border-bottom: 1px solid var(--border); cursor: pointer; }
.mcp-grant:hover { background: var(--surface); }
.mcp-grant[data-disabled="true"] { opacity: .6; cursor: not-allowed; }
.mcp-grant-title { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; font-size: 14px; font-weight: 500; }
.mcp-grant-title code { font-size: 12px; font-weight: 400; color: var(--primary); }
.mcp-tools { display: flex; flex-wrap: wrap; gap: 2px 14px; margin-top: 4px; font-size: 12px; line-height: 1.6; color: var(--muted-foreground); }
.mcp-footer { display: flex; align-items: center; justify-content: space-between; gap: 20px; padding: 16px 24px; }
.mcp-footer p { font-size: 13px; line-height: 1.6; color: var(--muted-foreground); }
.mcp-request { display: flex; flex-direction: column; gap: 12px; padding: 18px 24px; }
.mcp-request + .mcp-request { border-top: 1px solid var(--border); }
.mcp-request[data-status="pending"] { background: color-mix(in oklab, var(--primary) 5%, var(--card)); }
.mcp-request > header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
.mcp-request > header code { font-size: 13px; font-weight: 600; overflow-wrap: anywhere; }
.mcp-request dl { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px 20px; font-size: 13px; }
.mcp-request dt { font-size: 12px; color: var(--muted-foreground); }
.mcp-request dd { font-weight: 500; overflow-wrap: anywhere; }
@media (max-width: 1100px) { .mcp-layout { grid-template-columns: minmax(0, 1fr); } }
</style>
