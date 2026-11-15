import { assistantApi, type AssistantSettings } from '@/api/assistant'
import { apiUrl } from '@/api/client'
import { isApiError } from '@/api/errors'
import { AssistantAudio, isCanonicalOpusPacket } from './audio'
import { clientHello, parseServerEvent, type ServerEvent } from './protocol'

export type AssistantState = 'disconnected' | 'unconfigured' | 'disabled' | 'auth_error' | 'connecting' | 'handshaking' | 'ready' | 'listening' | 'processing' | 'speaking' | 'aborting' | 'reconnecting' | 'uncertain' | 'error'
interface Callbacks {
  state: (state: AssistantState) => void
  event: (event: ServerEvent) => void
  error: (code: string) => void
  settings: (settings: AssistantSettings) => void
  level?: (value: number) => void
  microphone?: (enabled: boolean) => void
}
const TURN_STALL_MILLISECONDS = 120000
interface Waiter { resolve: () => void; reject: (error: Error) => void; timer: ReturnType<typeof setTimeout> }

export class WebAssistantClient {
  private socket?: WebSocket
  private session?: string
  private generation = 0
  private turnGeneration = 0
  private state: AssistantState = 'disconnected'
  private waiter?: Waiter
  private connecting?: Promise<void>
  private request?: AbortController
  private retry?: ReturnType<typeof setTimeout>
  private retries = 0
  private turnTimeout?: ReturnType<typeof setTimeout>
  private turnActivity = 0
  private continuousMicrophone = false
  private playbackDraining = false
  // Opt into reminder delivery for this connection (the session a Wake Signal opened).
  private reminders = false
  // The Reminder being spoken; `played` is owed once its audio has drained.
  private reminder?: { reminder_id: string; attempt_id: string }
  readonly audio: AssistantAudio
  constructor(private readonly callbacks: Callbacks) {
    this.audio = new AssistantAudio(code => {
      this.callbacks.error(code)
      if (this.continuousMicrophone) void this.stopMicrophone().catch(() => this.fail('capture_stop_failed'))
      else if (this.state === 'listening') this.interrupt()
    }, callbacks.level)
  }
  private setState(state: AssistantState) { this.state = state; this.callbacks.state(state) }
  private wait(milliseconds: number) {
    return new Promise<void>((resolve, reject) => {
      this.waiter = { resolve, reject, timer: setTimeout(() => this.settle(new Error('server_ack_timeout')), milliseconds) }
    })
  }
  private settle(error?: Error) {
    if (!this.waiter) return
    const waiter = this.waiter
    this.waiter = undefined
    clearTimeout(waiter.timer)
    if (error) waiter.reject(error); else waiter.resolve()
  }
  connect(options: { reminders?: boolean } = {}): Promise<void> {
    if (this.connecting) return this.connecting
    if (this.session && this.socket?.readyState === WebSocket.OPEN) return Promise.resolve()
    this.cleanup()
    this.reminders = options.reminders ?? false
    const generation = this.generation
    const controller = new AbortController()
    this.request = controller
    this.connecting = this.open(generation, controller).finally(() => {
      if (generation === this.generation) this.connecting = undefined
    })
    return this.connecting
  }
  private async open(generation: number, controller: AbortController) {
    this.setState('connecting')
    try {
      const settings = await assistantApi.settings(controller.signal)
      if (generation !== this.generation) return
      this.callbacks.settings(settings)
      if (!settings.configured || !settings.enabled) {
        this.setState(settings.configured ? 'disabled' : 'unconfigured')
        return
      }
      let lease = await assistantApi.ticket(controller.signal)
      if (generation !== this.generation) return
      const url = new URL(apiUrl('/voice/v1/'), window.location.origin)
      if (!['http:', 'https:'].includes(url.protocol)) throw new Error('invalid_api_origin')
      url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
      if (url.protocol === 'ws:' && !['localhost', '127.0.0.1', '[::1]'].includes(url.hostname) && window.location.protocol === 'https:') throw new Error('insecure_websocket')
      url.search = new URLSearchParams({ 'protocol-version': '1', 'device-id': lease.device_id, 'client-id': lease.client_id, ticket: lease.ticket }).toString()
      const socket = new WebSocket(url)
      // The socket owns the upgrade URL; no ticket is retained in UI state or errors.
      lease = { ...lease, ticket: '' }
      url.search = ''
      this.socket = socket
      socket.binaryType = 'arraybuffer'
      const handshake = this.wait(10000)
      socket.onopen = () => {
        if (generation !== this.generation) return
        this.setState('handshaking')
        socket.send(JSON.stringify(this.reminders ? { ...clientHello, features: { ...clientHello.features, reminders: true } } : clientHello))
      }
      socket.onmessage = (event: MessageEvent) => {
        if (generation !== this.generation) return
        this.turnActivity = Date.now()
        try {
          if (event.data instanceof ArrayBuffer) {
            if (!this.session || !['speaking', 'aborting'].includes(this.state)) throw new Error('unexpected_audio')
            if (this.state === 'aborting') {
              if (!isCanonicalOpusPacket(event.data)) throw new Error('invalid_audio_frame')
              return
            }
            this.audio.receive(event.data)
            return
          }
          if (typeof event.data !== 'string') throw new Error('invalid_frame')
          const message = parseServerEvent(event.data, this.session)
          if (!message) return
          if (message.type === 'hello') {
            if (this.state !== 'handshaking') throw new Error('invalid_hello')
            this.session = message.session_id
            this.retries = 0
            this.setState('ready')
            this.settle()
            return
          }
          if (!this.session) throw new Error('hello_required')
          this.receive(message)
        } catch { this.fail('protocol_error') }
      }
      socket.onerror = () => { if (generation === this.generation) this.callbacks.error('websocket_failed') }
      socket.onclose = event => {
        if (generation !== this.generation) return
        const active = !['ready', 'connecting', 'handshaking'].includes(this.state)
        // 1000 is the server ending the session on request, after its last TTS frame.
        const ended = event.code === 1000
        // The server may end a session on request (normal, going-away or status-less close);
        // only an abnormal drop or a policy close is reported as an error.
        if (event.code === 1008) this.callbacks.error('configuration_changed')
        else if (![1000, 1001, 1005].includes(event.code)) this.callbacks.error(active ? 'delivery_unknown' : 'connection_closed')
        if (ended && this.state === 'speaking') {
          // The farewell is still buffered locally: let it play out before going offline.
          this.cleanup(true)
          const drained = this.generation
          this.audio.finishPlayback(() => {
            if (drained !== this.generation) return
            this.audio.disconnect()
            this.setState('disconnected')
          })
          return
        }
        this.cleanup()
        this.setState(active && !ended ? 'uncertain' : 'disconnected')
        if (event.code !== 1008 && !ended && this.retries < 3) {
          const delay = 1000 * 2 ** this.retries++
          this.retry = setTimeout(() => { this.setState('reconnecting'); void this.connect({ reminders: this.reminders }).catch(() => {}) }, delay)
        }
      }
      await handshake
    } catch (error) {
      if (generation !== this.generation) return
      this.cleanup()
      const code = isApiError(error) ? error.code : error instanceof Error ? error.message : 'connection_failed'
      this.callbacks.error(code)
      this.setState(isApiError(error) && error.status === 401 ? 'auth_error' : 'error')
      throw new Error(code)
    }
  }
  private receive(event: ServerEvent) {
    if (event.type === 'turn_status') {
      if (event.state === 'listening_ready') {
        if (this.state === 'aborting') return
        if (this.state !== 'listening' || !this.waiter) throw new Error('unexpected_ack')
        this.settle()
      } else {
        this.settle(new Error(event.reason ?? event.state))
        clearTimeout(this.turnTimeout)
        if (!this.continuousMicrophone) this.audio.cancelMicrophone()
        if (event.state !== 'completed') { this.playbackDraining = false; this.audio.cancelPlayback() }
        // A rejected Auto listen:start has no VAD worker; do not leave the
        // microphone streaming into a session that cannot accept audio.
        if (event.state === 'rejected' && this.continuousMicrophone) {
          void this.stopMicrophone().catch(() => this.fail('capture_stop_failed'))
        }
        if (event.state === 'completed') {
          const generation = this.generation
          this.playbackDraining = true
          this.audio.finishPlayback(() => {
            if (generation !== this.generation || !this.playbackDraining) return
            this.playbackDraining = false
            this.setState(this.continuousMicrophone ? 'listening' : 'ready')
          })
        } else this.setState(this.continuousMicrophone ? 'listening' : 'ready')
      }
    } else if (event.type === 'stt' || event.type === 'llm') {
      // Auto VAD has no per-cycle listening_ready ACK. A transcript is the
      // observable boundary between live capture and response generation.
      if (this.continuousMicrophone && (this.state === 'listening' || event.type === 'stt' && this.playbackDraining)) {
        this.playbackDraining = false
        this.processing()
      }
    } else if (event.type === 'tts') {
      if (this.state === 'aborting') return
      if (event.state === 'start') {
        this.playbackDraining = false
        this.audio.beginPlayback()
        this.setState('speaking')
        if (event.source === 'reminder' && event.reminder_id && event.attempt_id) {
          // With the speaker muted or blocked the Reminder is still delivered: the chat shows its
          // text. Reporting a failure instead would make the server retry into the same silence.
          this.reminder = { reminder_id: event.reminder_id, attempt_id: event.attempt_id }
        }
      } else if (event.state === 'result') {
        this.callbacks.event(event)
        this.directSpeechEnded(event.outcome === 'completed')
        return
      }
      // Writer completion starts the final playback drain before releasing the next turn.
    }
    this.callbacks.event(event)
  }
  /** Direct Speech has no turn_status: its `result` ends the turn, and a played Reminder is acknowledged only after the speaker drained. */
  private directSpeechEnded(completed: boolean) {
    if (this.state !== 'speaking') { this.reminder = undefined; return }
    const idle = () => this.setState(this.continuousMicrophone ? 'listening' : 'ready')
    if (!completed) { this.reminder = undefined; this.audio.cancelPlayback(); idle(); return }
    const generation = this.generation
    this.playbackDraining = true
    this.audio.finishPlayback(() => {
      if (generation !== this.generation || !this.playbackDraining) return
      this.playbackDraining = false
      this.reminderEvent('played')
      idle()
    })
  }
  private reminderEvent(event: 'played') {
    const reminder = this.reminder
    this.reminder = undefined
    if (!reminder) return
    try { this.send({ type: 'reminder', event, ...reminder }) } catch { /* The server times the attempt out. */ }
  }
  private send(command: Record<string, unknown>) {
    if (!this.socket || this.socket.readyState !== WebSocket.OPEN || !this.session) throw new Error('not_connected')
    this.socket.send(JSON.stringify({ ...command, session_id: this.session }))
  }
  private async listen() {
    if (this.state !== 'ready') throw new Error('turn_busy')
    this.audio.cancelPlayback()
    const turn = ++this.turnGeneration
    const generation = this.generation
    this.setState('listening')
    const ready = this.wait(10000)
    try {
      this.send({ type: 'listen', state: 'start', mode: 'manual' })
      await ready
      if (generation !== this.generation || turn !== this.turnGeneration || !['listening'].includes(this.state)) throw new Error('cancelled')
    } catch (error) {
      if (generation === this.generation && turn === this.turnGeneration && this.session && this.state !== 'ready') this.interrupt()
      throw error
    }
  }
  private processing() {
    clearTimeout(this.turnTimeout)
    this.setState('processing')
    this.turnActivity = Date.now()
    this.watchTurn(TURN_STALL_MILLISECONDS)
  }
  // A paced spoken response can outlast any fixed turn deadline, so the turn is
  // abandoned only after the server has been silent for the whole stall limit.
  private watchTurn(milliseconds: number) {
    this.turnTimeout = setTimeout(() => {
      const remaining = TURN_STALL_MILLISECONDS - (Date.now() - this.turnActivity)
      if (remaining > 0) { this.watchTurn(remaining); return }
      this.callbacks.error('delivery_unknown')
      this.cleanup()
      this.setState('uncertain')
    }, milliseconds)
  }
  async sendText(text: string) {
    if (!text.trim() || [...text.trim()].length > 4096) throw new Error('invalid_text')
    await this.listen()
    this.send({ type: 'listen', state: 'detect', text: text.trim() })
    this.processing()
  }
  async startMicrophone() {
    if (this.state !== 'ready' || this.continuousMicrophone) throw new Error('turn_busy')
    const generation = this.generation
    // The server's Auto VAD detects end-of-speech; the microphone remains open
    // across ASR, LLM, TTS and subsequent turns until explicitly disabled.
    this.continuousMicrophone = true
    this.callbacks.microphone?.(true)
    this.setState('listening')
    try {
      this.send({ type: 'listen', state: 'start', mode: 'auto' })
      await this.audio.startMicrophone(packet => {
        if (generation !== this.generation || !this.continuousMicrophone) return
        if (this.playbackDraining) return
        if (!this.socket || this.socket.readyState !== WebSocket.OPEN || this.socket.bufferedAmount > 65536) {
          this.callbacks.error('audio_backpressure')
          void this.stopMicrophone().catch(() => this.fail('capture_stop_failed'))
          return
        }
        this.socket.send(packet)
      })
    } catch (error) {
      // Permission can resolve after Stop/Disconnect; it must not revive capture
      // or interfere with a later conversation.
      if (generation !== this.generation || !this.continuousMicrophone) return
      this.continuousMicrophone = false
      this.callbacks.microphone?.(false)
      this.audio.cancelMicrophone()
      try { this.send({ type: 'listen', state: 'stop' }) } catch { /* A closed socket is cleaned up elsewhere. */ }
      this.setState('ready')
      throw error
    }
  }
  async stopMicrophone() {
    if (!this.continuousMicrophone) return
    this.continuousMicrophone = false
    this.callbacks.microphone?.(false)
    const generation = this.generation
    try {
      await this.audio.stopMicrophone()
    } finally {
      if (generation === this.generation && this.session) {
        this.send({ type: 'listen', state: 'stop' })
        if (this.state === 'listening') this.setState('ready')
      }
    }
  }
  interrupt() {
    // Stopping a farewell that outlived its closed session just ends local playback.
    if (!this.session && this.state === 'speaking') { this.disconnect(); return }
    if (!this.session || !['listening', 'processing', 'speaking'].includes(this.state)) return
    if (!this.continuousMicrophone) this.audio.cancelMicrophone()
    this.audio.cancelPlayback()
    if (this.playbackDraining) {
      this.playbackDraining = false
      this.setState(this.continuousMicrophone ? 'listening' : 'ready')
      return
    }
    this.settle(new Error('cancelled'))
    this.send({ type: 'abort' })
    this.setState('aborting')
  }
  private fail(code: string) {
    this.callbacks.error(code)
    const active = ['listening', 'processing', 'speaking', 'aborting'].includes(this.state)
    this.cleanup()
    this.setState(active ? 'uncertain' : 'error')
  }
  private cleanup(keepPlayback = false) {
    ++this.generation
    this.playbackDraining = false
    this.reminder = undefined
    this.continuousMicrophone = false
    this.callbacks.microphone?.(false)
    this.request?.abort()
    this.request = undefined
    clearTimeout(this.retry)
    clearTimeout(this.turnTimeout)
    this.settle(new Error('connection_closed'))
    if (keepPlayback) this.audio.cancelMicrophone(); else this.audio.disconnect()
    if (this.socket) {
      this.socket.onopen = this.socket.onmessage = this.socket.onerror = this.socket.onclose = null
      this.socket.close()
    }
    this.socket = undefined
    this.session = undefined
    this.connecting = undefined
  }
  disconnect() { this.cleanup(); this.retries = 0; this.setState('disconnected') }
}
