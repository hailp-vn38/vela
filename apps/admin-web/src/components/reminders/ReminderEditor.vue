<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { Clock, CalendarClock, Speaker } from '@lucide/vue'
import { remindersApi, type AgentReminderPage, type Reminder, type ReminderInput } from '@/api/reminders'
import { formatApiError, isApiError } from '@/api/errors'
import BaseModal from '@/components/admin/BaseModal.vue'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'

type Device = AgentReminderPage['devices'][number]
const props = withDefaults(defineProps<{
  agentId?: string
  reminder?: Reminder
  initialDevice?: string
  knownDevices?: Device[]
  fixedDevice?: Device
}>(), { initialDevice: '', knownDevices: () => [] })
const formId = useId()
const open = defineModel<boolean>({ required: true })
const emit = defineEmits<{ saved: [deviceId: string]; conflict: [] }>()
const { t } = useI18n()
const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone
function localInput(ms: number) {
  const date = new Date(ms)
  return new Date(ms - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16)
}
const initialTime = props.reminder ? localInput(props.reminder.due_at_ms) : ''
const messageInput = ref<HTMLTextAreaElement>()
let restoreFocus: HTMLElement | null = null
const message = ref(props.reminder?.message ?? '')
const mode = ref(props.reminder ? 'absolute' : 'relative')
const duration = ref(15)
const unit = ref(60)
const at = ref(initialTime)
const target = ref(props.fixedDevice?.device_id ?? props.reminder?.device_id ?? props.initialDevice)
const devices = ref<Device[]>(props.fixedDevice ? [props.fixedDevice] : [...props.knownDevices])
const devicePage = ref(1)
const deviceHasMore = ref(false)
const loading = ref(false)
const saving = ref(false)
const conflicted = ref(false)
const error = ref('')
const pickerError = ref('')
let mutation: { payload: string; key: string } | undefined
let active: AbortController | undefined
let alive = true
const selected = computed(() => devices.value.find(item => item.device_id === target.value))
const label = computed(() => selected.value?.name || target.value)
const validMessage = computed(() => !!message.value.trim() && [...message.value.trim()].length <= 1024 && !/[\u0000-\u001f\u007f-\u009f]/u.test(message.value.trim()))
function validTime() {
  if (mode.value === 'relative') return Number.isInteger(duration.value) && duration.value >= 1 && duration.value * unit.value <= 31536000
  const ms = Date.parse(at.value)
  return Number.isFinite(ms) && localInput(ms) === at.value && (!!props.reminder && at.value === initialTime || ms > Date.now() && ms - Date.now() <= 31536000 * 1000)
}
const valid = computed(() => validMessage.value && validTime() && !!target.value && (!!props.reminder || selected.value?.enabled === true))
async function loadDevices(nextPage = devicePage.value) {
  if (!props.agentId || props.fixedDevice) return
  active?.abort()
  const controller = new AbortController()
  active = controller
  loading.value = true
  pickerError.value = ''
  try {
    const result = await remindersApi.listAgent(props.agentId, { device_page: nextPage, page: 1, status: 'pending' }, controller.signal)
    if (!alive || controller.signal.aborted) return
    // Keep an already selected device visible as more picker windows are loaded.
    const known = new Map(devices.value.map(item => [item.device_id, item]))
    result.devices.forEach(item => known.set(item.device_id, item))
    devices.value = [...known.values()]
    devicePage.value = nextPage
    deviceHasMore.value = result.device_has_more
    if (!target.value && nextPage === 1 && !result.device_has_more) {
      const enabled = result.devices.filter(item => item.enabled)
      if (enabled.length === 1) target.value = enabled[0]!.device_id
    }
  } catch (cause) {
    if (alive && !controller.signal.aborted) pickerError.value = formatApiError(cause)
  } finally {
    if (active === controller) loading.value = false
  }
}
function quick(minutes: number) { mode.value = 'relative'; duration.value = minutes; unit.value = 60 }
async function save() {
  if (saving.value || conflicted.value || !valid.value) return
  if (!validTime()) { error.value = t('reminders.scheduleError'); return }
  const item = props.reminder
  const input: ReminderInput = { message: message.value.trim() }
  // A text-only edit must preserve the exact stored instant, including seconds and timezone.
  if (!item || mode.value !== 'absolute' || at.value !== initialTime) {
    input.timezone = timezone
    if (mode.value === 'relative') input.delay_seconds = duration.value * unit.value
    else input.scheduled_at = new Date(at.value).toISOString()
  }
  const payload = JSON.stringify([props.agentId, target.value, item?.id, item?.row_revision, input])
  if (mutation?.payload !== payload) mutation = { payload, key: crypto.randomUUID() }
  saving.value = true
  error.value = ''
  try {
    if (item) await remindersApi.update(item.device_id, item.id, item.row_revision, input, mutation.key, props.agentId)
    else await remindersApi.create(target.value, input, mutation.key, props.agentId)
    if (!alive) return
    emit('saved', target.value)
    open.value = false
  } catch (cause) {
    if (!alive) return
    if (isApiError(cause) && cause.code === 'revision_conflict') {
      conflicted.value = true
      error.value = t('reminders.editorConflict')
      emit('conflict')
    } else error.value = formatApiError(cause)
  } finally {
    if (alive) saving.value = false
  }
}
onMounted(() => {
  restoreFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
  messageInput.value?.focus()
  if (!props.reminder && !props.fixedDevice) void loadDevices()
})
onBeforeUnmount(() => {
  alive = false
  active?.abort()
  if (restoreFocus?.isConnected) restoreFocus.focus()
})
</script>

<template>
  <BaseModal v-model="open" :title="t(reminder ? 'reminders.editTitle' : 'reminders.create')" :description="t('reminders.editorHelp')" width-class="max-w-lg" :close-disabled="saving">
    <form :id="formId" class="space-y-5" @submit.prevent="save">
      <fieldset class="space-y-5" :disabled="saving || conflicted">
        <label v-if="!reminder && !fixedDevice" class="block space-y-2 text-sm font-medium">
          <span class="flex items-center gap-2"><Speaker :size="15" aria-hidden="true" />{{ t('reminders.playOn') }}</span>
          <select v-model="target" data-field="device" class="admin-input w-full" required :disabled="loading">
            <option value="">{{ t('reminders.chooseDevice') }}</option>
            <option v-for="item in devices" :key="item.device_id" :value="item.device_id" :disabled="!item.enabled">{{ item.name || item.device_id }}{{ !item.enabled ? ` · ${t('reminders.deviceDisabled')}` : '' }}</option>
          </select>
        </label>
        <div v-else class="flex items-center gap-2 rounded-lg border bg-muted/30 p-3 text-sm"><Speaker :size="16" aria-hidden="true" /><span class="text-muted-foreground">{{ t('reminders.playOn') }}</span><strong class="min-w-0 break-words">{{ label }}</strong></div>
        <p v-if="loading" role="status" class="text-xs text-muted-foreground">{{ t('common.loading') }}</p>
        <p v-if="!reminder && !fixedDevice && !loading && !devices.some(item => item.enabled) && !deviceHasMore && !pickerError" class="text-sm text-muted-foreground">{{ t('reminders.noDevices') }}</p>
        <div v-if="!reminder && !fixedDevice && deviceHasMore" class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
          <span>{{ t('reminders.moreDevicesHelp') }}</span><Button data-action="more-devices" size="sm" variant="outline" :disabled="loading" @click="loadDevices(devicePage + 1)">{{ t('reminders.loadMoreDevices') }}</Button>
        </div>
        <label class="block space-y-2 text-sm font-medium"><span>{{ t('reminders.message') }}</span><textarea ref="messageInput" v-model="message" data-field="message" class="admin-input w-full resize-y" rows="3" required maxlength="1024" :placeholder="t('reminders.messagePlaceholder')" /></label>
        <p v-if="message.trim() && !validMessage" class="text-xs text-danger">{{ t('reminders.messageError') }}</p>
        <div class="space-y-3">
          <div class="grid grid-cols-2 gap-1 rounded-lg border bg-muted/40 p-1" role="group" :aria-label="t('reminders.timeMode')">
            <Button data-mode="relative" class="reminder-choice" size="sm" :variant="mode === 'relative' ? 'outline' : 'ghost'" :aria-pressed="mode === 'relative'" @click="mode = 'relative'"><Clock :size="14" />{{ t('reminders.afterLabel') }}</Button>
            <Button data-mode="absolute" class="reminder-choice" size="sm" :variant="mode === 'absolute' ? 'outline' : 'ghost'" :aria-pressed="mode === 'absolute'" @click="mode = 'absolute'"><CalendarClock :size="14" />{{ t('reminders.atLabel') }}</Button>
          </div>
          <template v-if="mode === 'relative'">
            <div class="grid grid-cols-4 gap-2">
              <Button v-for="minutes in [5, 15, 30, 60]" :key="minutes" :data-minutes="minutes" class="reminder-choice" size="sm" :variant="duration * unit === minutes * 60 ? 'secondary' : 'outline'" :aria-pressed="duration * unit === minutes * 60" @click="quick(minutes)">{{ t('reminders.minutePreset', { count: minutes }) }}</Button>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <label class="space-y-2 text-sm"><span>{{ t('reminders.remindAfter') }}</span><input v-model.number="duration" data-field="duration" class="admin-input w-full" type="number" min="1" step="1" required /></label>
              <label class="space-y-2 text-sm"><span>{{ t('reminders.unit') }}</span><select v-model.number="unit" data-field="unit" class="admin-input w-full"><option :value="60">{{ t('reminders.minutes') }}</option><option :value="3600">{{ t('reminders.hours') }}</option><option :value="86400">{{ t('reminders.days') }}</option></select></label>
            </div>
          </template>
          <label v-else class="block space-y-2 text-sm"><span>{{ t('reminders.dateAndTime') }}</span><input v-model="at" data-field="at" type="datetime-local" class="admin-input w-full" required /></label>
          <p v-if="!validTime()" class="text-xs text-danger">{{ t('reminders.scheduleError') }}</p>
          <p class="text-xs text-muted-foreground">{{ t('reminders.timezoneHelp', { timezone }) }}</p>
        </div>
      </fieldset>
      <p v-if="pickerError" role="alert" class="rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm text-danger">{{ pickerError }} <Button size="sm" variant="outline" @click="loadDevices(deviceHasMore ? devicePage + 1 : devicePage)">{{ t('common.retry') }}</Button></p>
      <p v-if="error" role="alert" class="rounded-lg border border-danger/30 bg-danger/5 p-3 text-sm text-danger">{{ error }}</p>
      <p class="rounded-lg bg-muted/40 p-3 text-xs leading-relaxed text-muted-foreground">{{ t('reminders.syncHelp') }}</p>
    </form>
    <template #footer>
      <div class="flex justify-end gap-2">
        <Button variant="outline" :disabled="saving" @click="open = false">{{ t(conflicted ? 'common.close' : 'common.cancel') }}</Button>
        <Button data-action="save" type="submit" :form="formId" :disabled="saving || conflicted || !valid || loading">{{ t(saving ? 'reminders.saving' : 'common.save') }}</Button>
      </div>
    </template>
  </BaseModal>
</template>

<style scoped>
.reminder-choice[aria-pressed="true"] {
  border-color: var(--primary);
  background: var(--primary);
  color: var(--primary-foreground);
}
</style>
