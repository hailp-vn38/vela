import { defineStore } from 'pinia'
import { ref, shallowRef } from 'vue'
import type { AssistantSettings } from '@/api/assistant'
import { PushChannel, type PushState } from '@/lib/assistant/pushChannel'
import { WebAssistantClient, type AssistantState } from '@/lib/assistant/voiceClient'

// A Voice Session is open or opening; the push channel leaves the broker meanwhile (as on the firmware).
const SESSION_STATES: AssistantState[] = ['connecting', 'handshaking', 'ready', 'listening', 'processing', 'speaking', 'aborting', 'reconnecting']
const IDLE_STATES: AssistantState[] = ['disconnected', 'disabled', 'unconfigured', 'error', 'uncertain', 'auth_error']
// After a wake-opened session has spoken, close it once it stays idle this long.
const WAKE_SESSION_LINGER_MS = 3000
// A wake-opened session in which the server speaks nothing closes after this long.
const WAKE_EMPTY_SESSION_MS = 10000

export interface AssistantMessage { id: number; role: 'user' | 'assistant'; text: string; status: 'pending' | 'accepted' | 'completed' | 'failed' | 'cancelled' | 'uncertain' }
export const useAssistantStore = defineStore('assistant', () => {
  const visible = ref(false)
  const state = ref<AssistantState>('disconnected')
  const error = ref('')
  const settings = shallowRef<AssistantSettings>()
  const messages = ref<AssistantMessage[]>([])
  const activeTool = ref<{ name: string; turn_id: number } | null>(null)
  const muted = ref(true)
  const level = ref(0)
  const micEnabled = ref(false)
  let id = 0
  let pendingUser: AssistantMessage | undefined
  let response: AssistantMessage | undefined
  const pushState = ref<PushState>('stopped')
  let manuallyMuted = false
  let reminderSpeaking = false
  let wakeSession = false
  let wakeSpoke = false
  let wakeClose: ReturnType<typeof setTimeout> | undefined
  function endWakeSession() { wakeSession = false; wakeSpoke = false; clearTimeout(wakeClose); wakeClose = undefined }
  function add(role: AssistantMessage['role'], text: string, status: AssistantMessage['status']) {
    // Replace the previous message of the same role so only the latest user/agent bubble remains.
    messages.value = messages.value.filter(item => item.role !== role)
    const message: AssistantMessage = { id: ++id, role, text, status }
    messages.value.push(message)
    if (messages.value.length > 200) messages.value.shift()
    return messages.value[messages.value.length - 1]!
  }
  const client = new WebAssistantClient({
    level: value => { level.value = value },
    microphone: enabled => { micEnabled.value = enabled },
    state: value => {
      state.value = value
      syncPush(value)
      if (value !== 'processing') activeTool.value = null
      if (value === 'uncertain') {
        if (pendingUser) pendingUser.status = 'uncertain'
        if (response) response.status = 'uncertain'
      }
      muted.value = client.audio.muted
    },
    settings: value => { settings.value = value },
    error: code => { error.value = code; muted.value = client.audio.muted },
    event: event => {
      if (event.type === 'stt') {
        if (pendingUser) { pendingUser.text = event.text; pendingUser.status = 'accepted' }
        else pendingUser = add('user', event.text, 'accepted')
      } else if (event.type === 'llm') {
        response ??= add('assistant', '', 'pending')
        if (response.text.length + event.text.length > 262144) { error.value = 'response_too_large'; client.disconnect(); return }
        response.text += event.text
      } else if (event.type === 'tts') {
        // A Reminder has no llm text: show what is being spoken.
        if (event.state === 'start') reminderSpeaking = event.source === 'reminder'
        else if (event.state === 'result' && event.outcome === 'completed' && event.reminder_id) push.markDelivered(event.reminder_id)
        else if (event.state === 'sentence_start' && reminderSpeaking && event.text) add('assistant', event.text, 'completed')
      } else if (event.type === 'tool') {
        if (event.state === 'started' && state.value === 'processing') {
          activeTool.value = { name: event.name, turn_id: event.turn_id }
        } else if (event.state !== 'started' && activeTool.value?.turn_id === event.turn_id && activeTool.value.name === event.name) {
          activeTool.value = null
        }
      } else if (event.type === 'turn_status' && event.state !== 'listening_ready') {
        activeTool.value = null
        const status = event.state === 'rejected' ? 'failed' : event.state
        if (pendingUser) pendingUser.status = status
        if (response) response.status = status
        if (event.state === 'rejected' || event.state === 'failed') error.value = event.reason ?? 'turn_failed'
        pendingUser = undefined
        response = undefined
      }
    },
  })
  const push = new PushChannel({
    onState: value => { pushState.value = value },
    onWake: () => { void handleWake() },
  })
  function syncPush(value: AssistantState) {
    if (SESSION_STATES.includes(value)) push.pause()
    else if (IDLE_STATES.includes(value)) push.resume()
    if (!wakeSession) return
    if (value === 'speaking') { wakeSpoke = true; clearTimeout(wakeClose); wakeClose = undefined }
    else if (value === 'ready' && wakeSpoke && !wakeClose) wakeClose = setTimeout(() => { if (wakeSession) { endWakeSession(); client.disconnect() } }, WAKE_SESSION_LINGER_MS)
    else if (IDLE_STATES.includes(value)) endWakeSession()
  }
  /** A Wake Signal opens a silent Voice Session; the server then speaks the Reminder directly. */
  async function handleWake() {
    if (!IDLE_STATES.includes(state.value)) return
    endWakeSession()
    wakeSession = true
    visible.value = true
    // No click led here, so the browser may refuse audio: try briefly. If the speaker stays muted
    // the Reminder is still shown as text in the panel.
    if (!manuallyMuted && client.audio.muted) {
      const enabled = client.audio.enableSpeaker().then(() => { muted.value = client.audio.muted }, () => {})
      await Promise.race([enabled, new Promise(resolve => setTimeout(resolve, 1000))])
    }
    await connect({ reminders: true })
    // The server had nothing to say (already delivered elsewhere): do not hold the session open.
    if (wakeSession && !wakeSpoke && !wakeClose) wakeClose = setTimeout(() => { if (wakeSession && !wakeSpoke) { endWakeSession(); client.disconnect() } }, WAKE_EMPTY_SESSION_MS)
  }
  function startPush() { push.start() }
  function stopPush() { push.stop(); endWakeSession() }
  async function run(action: () => Promise<void>) {
    error.value = ''
    try { await action() } catch (e) {
      error.value = e instanceof Error && /^[a-z_]{1,64}$/.test(e.message) ? e.message : 'operation_failed'
    }
  }
  async function connect(options: { reminders?: boolean } = {}) { pendingUser = undefined; response = undefined; activeTool.value = null; await run(() => client.connect(options)) }
  async function open() { visible.value = true; if (['disconnected', 'disabled', 'unconfigured', 'error', 'uncertain'].includes(state.value)) await connect() }
  async function sendText(text: string) {
    if (state.value !== 'ready') return
    endWakeSession()
    activeTool.value = null
    pendingUser = add('user', text.trim(), 'pending')
    response = undefined
    await run(() => client.sendText(text))
    if (pendingUser?.status === 'pending' && error.value) pendingUser.status = 'failed'
  }
  async function startMicrophone() {
    endWakeSession()
    activeTool.value = null
    pendingUser = undefined
    response = undefined
    // Unlock TTS playback from the microphone click's user gesture; respect explicit mute.
    if (!manuallyMuted && client.audio.muted) {
      try { await client.audio.enableSpeaker(); muted.value = false } catch { /* Microphone and transcript remain usable without playback support. */ }
    }
    await run(() => client.startMicrophone())
  }
  async function toggleSpeaker() {
    await run(async () => {
      if (client.audio.muted) {
        await client.audio.enableSpeaker()
        if (state.value === 'speaking') client.audio.beginPlayback()
      } else client.audio.muteSpeaker()
      muted.value = client.audio.muted
      manuallyMuted = client.audio.muted
    })
  }
  function disconnect() {
    endWakeSession()
    client.disconnect()
    activeTool.value = null
    messages.value = []
    pendingUser = response = undefined
    error.value = ''
    settings.value = undefined
    muted.value = true
    micEnabled.value = false
    manuallyMuted = false
  }
  return { visible, state, pushState, startPush, stopPush, error, settings, messages, activeTool, muted, micEnabled, level, open, connect, sendText, startMicrophone, toggleSpeaker, disconnect,
    stopMicrophone: () => run(() => client.stopMicrophone()), interrupt: () => client.interrupt() }
})
