<script setup lang="ts">
import { ref, watch, onBeforeUnmount } from 'vue'
import { Bell, Bot, CalendarClock, CheckCircle2, Clock, Hourglass, Pencil, Plus, RefreshCw, Speaker, Trash2, XCircle } from '@lucide/vue'
import { remindersApi, type ReminderPage, type Reminder } from '@/api/reminders'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import ReminderEditor from '@/components/reminders/ReminderEditor.vue'
import { useReminderAgenda } from '@/components/reminders/useReminderAgenda'
import { formatApiError, isApiError } from '@/api/errors'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { syncLabelKey } from './syncStatus'

const props = withDefaults(defineProps<{
  deviceId: string
  deviceName?: string
  deviceEnabled?: boolean
  deviceKind?: 'physical' | 'web_assistant'
  agentId?: string
}>(), { deviceName: '', deviceEnabled: true, deviceKind: 'physical' })
const emit = defineEmits<{ changed: [] }>()
const { t, formatDateTime } = useI18n()
const result = ref<ReminderPage>()
const error = ref('')
const notice = ref('')
const loading = ref(false)
const deleting = ref(false)
const status = ref('pending')
const page = ref(1)
const editorOpen = ref(false)
const editing = ref<Reminder>()
const removing = ref<Reminder>()
const deleteOpen = ref(false)
const { groups, clock } = useReminderAgenda(() => result.value?.items ?? [])
const reminderStates = [
  { key: 'pending', icon: Clock }, { key: 'completed', icon: CheckCircle2 },
  { key: 'cancelled', icon: XCircle }, { key: 'expired', icon: Hourglass },
] as const
let active: AbortController | undefined
let scope = 0
let deletion: { identity: string; key: string } | undefined

async function load() {
  active?.abort()
  const controller = new AbortController()
  active = controller
  loading.value = true
  error.value = ''
  try {
    const data = await remindersApi.list(props.deviceId, status.value, page.value, controller.signal, props.agentId)
    if (controller.signal.aborted) return
    if (!data.items.length && page.value > 1 && data.total < (page.value - 1) * data.page_size + 1) {
      page.value = Math.max(1, Math.ceil(data.total / data.page_size))
      await load()
      return
    }
    result.value = data
  } catch (cause) {
    if (!controller.signal.aborted) error.value = formatApiError(cause)
  } finally {
    if (active === controller) loading.value = false
  }
}
function openEditor(item?: Reminder) {
  editing.value = item
  editorOpen.value = true
  notice.value = ''
}
async function saved() {
  notice.value = t('reminders.saved')
  status.value = 'pending'
  page.value = 1
  emit('changed')
  await load()
}
function filter(value: string) { status.value = value; page.value = 1; void load() }
function confirmDelete(item: Reminder) { removing.value = item; deleteOpen.value = true; notice.value = '' }
async function remove() {
  const item = removing.value
  if (!item || deleting.value) return
  const currentScope = scope
  const target = props.deviceId
  const agent = props.agentId
  const identity = JSON.stringify([target, agent, item.id, item.row_revision])
  if (deletion?.identity !== identity) deletion = { identity, key: crypto.randomUUID() }
  deleting.value = true
  error.value = ''
  try {
    await remindersApi.cancel(target, item.id, item.row_revision, deletion.key, agent)
    if (currentScope !== scope) return
    deletion = undefined
    notice.value = t('reminders.deleted')
    emit('changed')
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
watch(() => [props.deviceId, props.agentId], () => {
  scope++
  result.value = undefined
  error.value = ''; notice.value = ''
  editing.value = undefined; removing.value = undefined
  editorOpen.value = false; deleteOpen.value = false
  deletion = undefined; deleting.value = false
  status.value = 'pending'; page.value = 1
  void load()
}, { immediate: true })
onBeforeUnmount(() => { scope++; active?.abort() })
</script>

<template>
  <section class="device-reminders reminders-board" :aria-label="t('reminders.title')">
    <header class="dr-header">
      <div class="dr-heading"><span class="dr-icon"><CalendarClock :size="18" aria-hidden="true" /></span><div><h2>{{ t('reminders.title') }}</h2><p>{{ t('reminders.deviceHelp') }}</p></div></div>
      <div class="rb-actions">
        <Button size="icon" variant="ghost" :aria-label="t('common.refresh')" :disabled="loading || deleting" @click="load"><RefreshCw :size="15" :class="{ 'animate-spin': loading }" /></Button>
        <Button data-action="create" size="sm" :disabled="!result || deleting || !deviceEnabled" @click="openEditor()"><Plus :size="15" />{{ t('reminders.create') }}</Button>
      </div>
    </header>
    <div class="dr-target"><component :is="deviceKind === 'web_assistant' ? Bot : Speaker" :size="15" aria-hidden="true" /><span>{{ t('reminders.playOn') }}</span><strong>{{ deviceName || deviceId }}</strong><span v-if="!deviceEnabled" class="dr-disabled">{{ t('reminders.deviceDisabled') }}</span></div>
    <div class="rb-statuses dr-statuses" role="group" :aria-label="t('reminders.filter')">
      <button v-for="state in reminderStates" :key="state.key" type="button" :data-status="state.key" :aria-pressed="status === state.key" :disabled="loading" @click="filter(state.key)"><component :is="state.icon" :size="14" aria-hidden="true" /><span>{{ t(`reminders.${state.key}`) }}</span><strong v-if="status === state.key && result && !loading">{{ result.total }}</strong></button>
      <button type="button" data-status="" :aria-pressed="status === ''" :disabled="loading" @click="filter('')"><span>{{ t('reminders.all') }}</span><strong v-if="status === '' && result && !loading">{{ result.total }}</strong></button>
    </div>
    <p v-if="result?.schedule_summary.reminder_capable === false" class="dr-warning">{{ t('reminders.unsupported') }}</p>
    <p v-if="notice" role="status" class="rb-notice"><CheckCircle2 :size="15" aria-hidden="true" />{{ notice }}</p>
    <p v-if="error" role="alert" class="dr-error">{{ error }}</p>
    <div v-if="loading" role="status" aria-busy="true" class="space-y-3"><span class="sr-only">{{ t('common.loading') }}</span><div v-for="row in 2" :key="row" class="card-shimmer space-y-3 rounded-xl border border-border p-5" aria-hidden="true"><div class="h-4 w-2/3 rounded bg-muted/60" /><div class="h-3 w-1/3 rounded bg-muted/40" /></div></div>
    <div v-else-if="result && !result.items.length && !error" class="rb-empty dr-empty"><span class="rb-empty-icon"><Bell :size="26" aria-hidden="true" /></span><h3>{{ t(status === 'pending' ? 'reminders.noUpcoming' : 'reminders.empty') }}</h3><p>{{ t('reminders.emptyHelp') }}</p><Button v-if="deviceEnabled" size="sm" variant="outline" @click="openEditor()"><Plus :size="14" />{{ t('reminders.create') }}</Button></div>
    <div v-if="!loading" class="rb-agenda">
      <section v-for="group in groups" :key="group.key" class="rb-day">
        <h3>{{ group.label }}<span>{{ group.items.length }}</span></h3>
        <ul><li v-for="item in group.items" :key="item.id" :data-reminder="item.id" class="rb-item">
          <time class="rb-clock" :datetime="new Date(item.due_at_ms).toISOString()" :title="formatDateTime(new Date(item.due_at_ms))">{{ clock(item.due_at_ms) }}<span>{{ t('reminders.localTime') }}</span></time>
          <div class="rb-item-main"><p class="rb-message">{{ item.message }}</p><div class="rb-meta"><span class="rb-state" :data-state="item.status">{{ t(`reminders.${item.status}` as Parameters<typeof t>[0]) }}</span></div><p v-if="item.status === 'pending'" class="rb-sync">{{ t(syncLabelKey(item.sync_status)) }}</p></div>
          <div v-if="item.status === 'pending'" class="rb-actions rb-item-actions"><Button data-action="edit" size="sm" variant="outline" :disabled="deleting" @click="openEditor(item)"><Pencil :size="13" />{{ t('reminders.edit') }}</Button><Button data-action="delete" size="sm" variant="ghost" class="rb-delete" :aria-label="`${t('reminders.delete')}: ${item.message}`" :disabled="deleting" @click="confirmDelete(item)"><Trash2 :size="14" />{{ t('reminders.delete') }}</Button></div>
        </li></ul>
      </section>
    </div>
    <footer v-if="result && (page > 1 || result.has_more)" class="rb-pagination"><span>{{ t('reminders.pageSummary', { page, total: result.total }) }}</span><div class="rb-actions"><Button data-action="previous" size="sm" variant="outline" :disabled="page === 1 || loading" @click="page--; load()">{{ t('reminders.previous') }}</Button><Button data-action="next" size="sm" variant="outline" :disabled="!result.has_more || loading" @click="page++; load()">{{ t('reminders.next') }}</Button></div></footer>
    <p class="dr-sync-help">{{ t('reminders.syncHelp') }}</p>
    <ReminderEditor v-if="editorOpen" :key="`${deviceId}:${agentId}`" v-model="editorOpen" :agent-id="agentId" :reminder="editing" :fixed-device="{ device_id: deviceId, name: deviceName || deviceId, enabled: deviceEnabled, kind: deviceKind }" @saved="saved" @conflict="load" />
    <ConfirmDialog v-model="deleteOpen" :title="t('reminders.deleteTitle')" :description="t('reminders.deleteHelp')" :confirm-label="t('reminders.delete')" tone="danger" @confirm="remove"><p class="break-words font-medium text-foreground">{{ removing?.message }}</p><p v-if="removing">{{ deviceName || deviceId }} · {{ formatDateTime(new Date(removing.due_at_ms)) }}</p></ConfirmDialog>
  </section>
</template>

<style scoped src="../../styles/shared/reminder-board.css"></style>
<style scoped src="./device-reminders.css"></style>
