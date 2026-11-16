<script setup lang="ts">
import { computed, ref, watch, onBeforeUnmount } from 'vue'
import { Bell, CalendarClock, CheckCircle2, Clock, Hourglass, XCircle, Plus, Pencil, Trash2, RefreshCw, SlidersHorizontal, Speaker, Bot } from '@lucide/vue'
import { remindersApi, type AgentReminderPage, type Reminder } from '@/api/reminders'
import { formatApiError, isApiError } from '@/api/errors'
import AgentReminderEditor from './AgentReminderEditor.vue'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { syncLabelKey } from '@/components/devices/syncStatus'

type Device = AgentReminderPage['devices'][number]
const props = defineProps<{ agentId: string }>()
const { t, locale, formatDateTime } = useI18n()
const data = ref<AgentReminderPage>()
const devices = ref<Device[]>([])
const error = ref('')
const notice = ref('')
const loading = ref(false)
const deleting = ref(false)
const device = ref('')
const status = ref('pending')
const from = ref('')
const to = ref('')
const page = ref(1)
const devicePage = ref(1)
const editorOpen = ref(false)
const editing = ref<Reminder>()
const removing = ref<Reminder>()
const deleteOpen = ref(false)
let active: AbortController | undefined
let scope = 0
let deletion: { identity: string; key: string } | undefined
const reminderStates = [
  { key: 'pending', icon: Clock }, { key: 'completed', icon: CheckCircle2 },
  { key: 'cancelled', icon: XCircle }, { key: 'expired', icon: Hourglass },
] as const
const totalCount = computed(() => data.value ? Object.values(data.value.kpi).reduce((a, b) => a + b, 0) : 0)
const isAssistant = (id: string) => devices.value.some(item => item.device_id === id && item.kind === 'web_assistant')
const deviceName = (id: string) => devices.value.find(item => item.device_id === id)?.name || id
const localDay = (date: Date) => `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`
const groups = computed(() => {
  const result: { key: string; label: string; items: Reminder[] }[] = []
  const today = new Date()
  const tomorrow = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1)
  for (const item of data.value?.items ?? []) {
    const date = new Date(item.due_at_ms)
    const key = localDay(date)
    let group = result.find(entry => entry.key === key)
    if (!group) {
      const label = key === localDay(today) ? t('reminders.today') : key === localDay(tomorrow) ? t('reminders.tomorrow')
        : date.toLocaleDateString(locale.value === 'vi' ? 'vi-VN' : 'en-US', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
      group = { key, label, items: [] }
      result.push(group)
    }
    group.items.push(item)
  }
  return result
})
function clock(ms: number) {
  return new Date(ms).toLocaleTimeString(locale.value === 'vi' ? 'vi-VN' : 'en-GB', { hour: '2-digit', minute: '2-digit' })
}
async function load() {
  active?.abort()
  const controller = new AbortController()
  active = controller
  loading.value = true
  error.value = ''
  const fromMs = from.value ? new Date(`${from.value}T00:00:00`).getTime() : undefined
  const toMs = to.value ? new Date(`${to.value}T23:59:59.999`).getTime() : undefined
  if ((fromMs !== undefined && !Number.isFinite(fromMs)) || (toMs !== undefined && !Number.isFinite(toMs)) || (fromMs !== undefined && toMs !== undefined && fromMs > toMs)) {
    error.value = t('reminders.dateRangeError')
    loading.value = false
    return
  }
  try {
    const result = await remindersApi.listAgent(props.agentId, {
      device_id: device.value || undefined, status: status.value || undefined,
      due_from_ms: fromMs, due_to_ms: toMs, page: page.value, device_page: devicePage.value,
    }, controller.signal)
    if (controller.signal.aborted) return
    // Keep names and the selected target when the device picker moves to another page.
    const known = new Map(devices.value.map(item => [item.device_id, item]))
    result.devices.forEach(item => known.set(item.device_id, item))
    devices.value = [...known.values()]
    if (!result.items.length && page.value > 1 && result.total < (page.value - 1) * result.page_size + 1) {
      page.value = Math.max(1, Math.ceil(result.total / result.page_size))
      await load()
      return
    }
    data.value = result
  } catch (cause) {
    if (!controller.signal.aborted) error.value = formatApiError(cause)
  } finally {
    if (active === controller) loading.value = false
  }
}
function filter() { page.value = 1; void load() }
function selectStatus(value: string) { status.value = value; filter() }
function resetDates() { from.value = ''; to.value = ''; filter() }
function openEditor(item?: Reminder) { editing.value = item; editorOpen.value = true; notice.value = '' }
async function saved(target: string) {
  notice.value = t('reminders.saved')
  status.value = 'pending'; page.value = 1
  if (device.value && device.value !== target) device.value = target
  await load()
}
function confirmDelete(item: Reminder) { removing.value = item; deleteOpen.value = true; notice.value = '' }
async function remove() {
  const item = removing.value
  if (!item || deleting.value) return
  const currentScope = scope
  const agent = props.agentId
  const identity = JSON.stringify([agent, item.device_id, item.id, item.row_revision])
  if (deletion?.identity !== identity) deletion = { identity, key: crypto.randomUUID() }
  deleting.value = true
  error.value = ''
  try {
    await remindersApi.cancel(item.device_id, item.id, item.row_revision, deletion.key, agent)
    if (currentScope !== scope) return
    deletion = undefined
    notice.value = t('reminders.deleted')
    await load()
  } catch (cause) {
    if (currentScope !== scope) return
    if (isApiError(cause) && cause.code === 'revision_conflict') {
      deletion = undefined
      await load()
      if (currentScope !== scope) return
      error.value = t('reminders.conflict')
    } else error.value = formatApiError(cause)
  } finally {
    if (currentScope === scope) deleting.value = false
  }
}
watch(() => props.agentId, () => {
  scope++
  data.value = undefined
  devices.value = []
  editorOpen.value = false
  editing.value = undefined
  removing.value = undefined
  deleteOpen.value = false
  deleting.value = false
  deletion = undefined
  notice.value = ''
  device.value = ''; status.value = 'pending'; from.value = ''; to.value = ''
  page.value = 1; devicePage.value = 1
  void load()
}, { immediate: true })
onBeforeUnmount(() => { scope++; active?.abort() })
</script>

<template>
  <section class="body-card body-stack reminders-board" :aria-label="t('reminders.title')">
    <header class="body-section-head">
      <div class="body-heading-copy">
        <span class="body-section-icon" aria-hidden="true"><CalendarClock :size="17" /></span>
        <div><h2>{{ t('reminders.title') }}</h2><p>{{ t('reminders.boardHelp') }}</p></div>
      </div>
      <div class="rb-actions">
        <Button size="icon" variant="ghost" :aria-label="t('common.refresh')" :disabled="loading || deleting" @click="load"><RefreshCw :size="15" :class="{ 'animate-spin': loading }" /></Button>
        <Button data-action="create" size="sm" :disabled="!data || deleting" @click="openEditor()"><Plus :size="15" />{{ t('reminders.create') }}</Button>
      </div>
    </header>

    <div class="rb-statuses" role="group" :aria-label="t('reminders.filter')">
      <button v-for="state in reminderStates" :key="state.key" type="button" :data-kpi="state.key" :data-status="state.key" :aria-pressed="status === state.key" :disabled="loading" @click="selectStatus(state.key)">
        <component :is="state.icon" :size="15" aria-hidden="true" />
        <span>{{ t(`reminders.${state.key}`) }}</span><strong>{{ data?.kpi[state.key] ?? '—' }}</strong>
      </button>
      <button type="button" data-status="" :aria-pressed="status === ''" :disabled="loading" @click="selectStatus('')"><span>{{ t('reminders.all') }}</span><strong>{{ data ? totalCount : '—' }}</strong></button>
    </div>

    <div class="rb-toolbar">
      <label class="rb-device"><Speaker :size="15" aria-hidden="true" /><span class="sr-only">{{ t('reminders.device') }}</span>
        <select v-model="device" data-filter="device" class="admin-input" :disabled="loading" @change="filter">
          <option value="">{{ t('reminders.allDevices') }}</option>
          <option v-for="item in devices" :key="item.device_id" :value="item.device_id">{{ item.name || item.device_id }}{{ !item.enabled ? ` · ${t('reminders.deviceDisabled')}` : '' }}</option>
        </select>
      </label>
      <div v-if="devicePage > 1 || data?.device_has_more" class="rb-actions rb-device-pages">
        <Button size="sm" variant="ghost" :aria-label="t('reminders.previousDevices')" :disabled="devicePage === 1 || loading" @click="devicePage--; load()">←</Button>
        <span>{{ t('reminders.devicePage', { page: devicePage }) }}</span>
        <Button data-action="next-devices" size="sm" variant="ghost" :aria-label="t('reminders.nextDevices')" :disabled="!data?.device_has_more || loading" @click="devicePage++; load()">→</Button>
      </div>
      <details class="rb-date-filter">
        <summary><SlidersHorizontal :size="14" aria-hidden="true" />{{ t('reminders.dateRange') }}<span v-if="from || to" class="rb-filter-dot" /></summary>
        <form class="rb-date-form" @submit.prevent="filter">
          <label>{{ t('reminders.from') }}<input v-model="from" data-filter="from" type="date" class="admin-input" /></label>
          <label>{{ t('reminders.to') }}<input v-model="to" data-filter="to" type="date" class="admin-input" /></label>
          <div class="rb-actions"><Button type="submit" size="sm" :disabled="loading">{{ t('reminders.apply') }}</Button><Button type="button" size="sm" variant="ghost" @click="resetDates">{{ t('reminders.clearFilters') }}</Button></div>
        </form>
      </details>
    </div>
    <p class="body-caption rb-count-help">{{ t('reminders.kpiHelp') }}</p>
    <p v-if="error" role="alert" class="body-alert">{{ error }}</p>
    <p v-if="notice" role="status" class="rb-notice"><CheckCircle2 :size="15" aria-hidden="true" />{{ notice }}</p>
    <div v-if="loading" role="status" aria-busy="true" class="space-y-3">
      <span class="sr-only">{{ t('common.loading') }}</span>
      <div v-for="row in 3" :key="row" class="card-shimmer space-y-3 rounded-xl border border-border p-5" aria-hidden="true"><div class="h-4 w-2/3 rounded bg-muted/60" /><div class="h-3 w-1/3 rounded bg-muted/40" /></div>
    </div>
    <div v-else-if="data && !data.items.length && !error" class="body-empty rb-empty">
      <span class="rb-empty-icon"><Bell :size="26" aria-hidden="true" /></span>
      <p>{{ t(status === 'pending' ? 'reminders.noUpcoming' : 'reminders.empty') }}</p>
      <p>{{ t('reminders.emptyHelp') }}</p>
      <Button size="sm" variant="outline" @click="openEditor()"><Plus :size="14" />{{ t('reminders.create') }}</Button>
    </div>
    <div v-if="!loading" class="rb-agenda">
      <section v-for="group in groups" :key="group.key" class="rb-day">
        <h3>{{ group.label }}<span>{{ group.items.length }}</span></h3>
        <ul>
          <li v-for="item in group.items" :key="item.id" :data-reminder="item.id" class="rb-item">
            <time class="rb-clock" :datetime="new Date(item.due_at_ms).toISOString()" :title="formatDateTime(new Date(item.due_at_ms))">{{ clock(item.due_at_ms) }}<span>{{ t('reminders.localTime') }}</span></time>
            <div class="rb-item-main">
              <p class="rb-message">{{ item.message }}</p>
              <div class="rb-meta">
                <RouterLink class="rb-device-tag" :to="isAssistant(item.device_id) ? { name: 'system-assistant' } : { name: 'device-detail', params: { deviceId: item.device_id } }" :title="item.device_id"><component :is="isAssistant(item.device_id) ? Bot : Speaker" :size="12" aria-hidden="true" />{{ deviceName(item.device_id) }}</RouterLink>
                <span class="rb-state" :data-state="item.status">{{ t(`reminders.${item.status}` as Parameters<typeof t>[0]) }}</span>
              </div>
              <p v-if="item.status === 'pending'" class="rb-sync">{{ t(syncLabelKey(item.sync_status)) }}</p>
            </div>
            <div v-if="item.status === 'pending'" class="rb-actions rb-item-actions">
              <Button data-action="edit" size="sm" variant="outline" :disabled="deleting" @click="openEditor(item)"><Pencil :size="13" />{{ t('reminders.edit') }}</Button>
              <Button data-action="delete" size="sm" variant="ghost" class="rb-delete" :aria-label="`${t('reminders.delete')}: ${item.message}`" :disabled="deleting" @click="confirmDelete(item)"><Trash2 :size="14" />{{ t('reminders.delete') }}</Button>
            </div>
          </li>
        </ul>
      </section>
    </div>
    <footer v-if="data && (page > 1 || data.has_more)" class="rb-pagination">
      <span>{{ t('reminders.pageSummary', { page, total: data.total }) }}</span>
      <div class="rb-actions"><Button size="sm" variant="outline" :disabled="page === 1 || loading" @click="page--; load()">{{ t('reminders.previous') }}</Button><Button size="sm" variant="outline" :disabled="!data.has_more || loading" @click="page++; load()">{{ t('reminders.next') }}</Button></div>
    </footer>
    <AgentReminderEditor v-if="editorOpen" :key="agentId" v-model="editorOpen" :agent-id="agentId" :reminder="editing" :initial-device="device" :known-devices="devices" @saved="saved" @conflict="load" />
    <ConfirmDialog v-model="deleteOpen" :title="t('reminders.deleteTitle')" :description="t('reminders.deleteHelp')" :confirm-label="t('reminders.delete')" tone="danger" @confirm="remove">
      <p class="break-words font-medium text-foreground">{{ removing?.message }}</p>
      <p v-if="removing">{{ deviceName(removing.device_id) }} · {{ formatDateTime(new Date(removing.due_at_ms)) }}</p>
    </ConfirmDialog>
  </section>
</template>

<style scoped src="./agent-reminders.css"></style>
