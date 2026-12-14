import type { IClientOptions, MqttClient } from 'mqtt'
import { assistantApi, type AssistantPushCredentials } from '@/api/assistant'
import { apiUrl } from '@/api/client'
import { isApiError } from '@/api/errors'

/**
 * Device Push Channel for the Floating Chat: the browser twin of the firmware's push channel
 * (ADR 0145). It keeps one MQTT connection to the broker, subscribes to the Device's `signal`
 * topic and hands every new Wake Signal to `onWake`. Like the firmware it is paused while a
 * Voice Session is open and it skips signals it has already handled or that have expired.
 * Only one browser tab (the leader, elected with a Web Lock) holds the connection.
 */
export interface WakeSignal { id: string; at: number; expires_at: number }
export type PushState = 'stopped' | 'standby' | 'connecting' | 'connected' | 'paused' | 'unavailable'

const WAKE_SIGNAL_VERSION = 1
const LOCK_NAME = 'vela-assistant-push-leader'
const HANDLED_KEY = 'vela.assistant.push.handled'
const HANDLED_LIMIT = 64
const BACKOFF_INITIAL_MS = 2000
const BACKOFF_MAX_MS = 60000

/** `null` for anything that is not a well-formed v1 wake signal (missing id/at is invalid). */
export function parseWakeSignal(payload: string): WakeSignal | null {
  let value: unknown
  try { value = JSON.parse(payload) } catch { return null }
  if (typeof value !== 'object' || value === null) return null
  const signal = value as Record<string, unknown>
  if (signal.v !== WAKE_SIGNAL_VERSION || signal.type !== 'wake') return null
  if (typeof signal.id !== 'string' || signal.id === '') return null
  if (!Number.isFinite(signal.at) || !Number.isFinite(signal.expires_at)) return null
  return { id: signal.id, at: signal.at as number, expires_at: signal.expires_at as number }
}

/** Remembers handled (id, at) pairs so a retained copy is not acted on twice, across tabs. */
export class HandledSignals {
  private ids: string[] = []
  constructor(private readonly storage: Pick<Storage, 'getItem' | 'setItem'> | undefined = safeStorage()) {
    try { const stored = JSON.parse(storage?.getItem(HANDLED_KEY) ?? '[]'); if (Array.isArray(stored)) this.ids = stored.filter(v => typeof v === 'string') } catch { /* start empty */ }
  }
  /**
   * The Reminder was spoken to the end here, so no signal for it needs a session any more. The
   * topic retains only the latest signal: a session opened for one Reminder also plays every other
   * due one, and the retained signal of those would otherwise open one more, empty session.
   */
  delivered(id: string) {
    this.ids = [...this.ids.filter(key => key !== deliveredKey(id)), deliveredKey(id)].slice(-HANDLED_LIMIT)
    try { this.storage?.setItem(HANDLED_KEY, JSON.stringify(this.ids)) } catch { /* memory copy still dedupes */ }
  }
  /** True the first time a signal is seen; false for a repeat or for a Reminder already delivered. */
  claim(signal: WakeSignal): boolean {
    const key = `${signal.id}:${signal.at}`
    // Pick up what other tabs handled, without forgetting what this tab did if storage is unusable.
    try { const stored = JSON.parse(this.storage?.getItem(HANDLED_KEY) ?? '[]'); if (Array.isArray(stored)) this.ids = [...new Set([...stored.filter(v => typeof v === 'string'), ...this.ids])] } catch { /* keep memory copy */ }
    if (this.ids.includes(key) || this.ids.includes(deliveredKey(signal.id))) return false
    this.ids = [...this.ids, key].slice(-HANDLED_LIMIT)
    try { this.storage?.setItem(HANDLED_KEY, JSON.stringify(this.ids)) } catch { /* memory copy still dedupes */ }
    return true
  }
}
const deliveredKey = (id: string) => `done:${id}`
function safeStorage() { try { return window.localStorage } catch { return undefined } }

export interface PushChannelOptions {
  onWake: (signal: WakeSignal) => void
  onState?: (state: PushState) => void
  now?: () => number
  handled?: HandledSignals
  /** Test seam. */
  connect?: (url: string, options: IClientOptions) => MqttClient | Promise<MqttClient>
}

export class PushChannel {
  private state: PushState = 'stopped'
  private client?: MqttClient
  private running = false
  private paused = false
  private leader = false
  private releaseLock?: () => void
  private retry?: ReturnType<typeof setTimeout>
  private backoff = BACKOFF_INITIAL_MS
  private request?: AbortController
  private readonly handled: HandledSignals
  private readonly now: () => number
  private readonly connectBroker: NonNullable<PushChannelOptions['connect']>
  constructor(private readonly options: PushChannelOptions) {
    this.handled = options.handled ?? new HandledSignals()
    this.now = options.now ?? Date.now
    // mqtt is large; load it only when this tab actually connects to the broker.
    this.connectBroker = options.connect ?? (async (url, opts) => (await import('mqtt')).default.connect(url, opts))
  }
  get current() { return this.state }
  private setState(state: PushState) { if (state !== this.state) { this.state = state; this.options.onState?.(state) } }

  start() {
    if (this.running) return
    this.running = true
    this.setState('standby')
    this.elect()
  }
  markDelivered(reminderId: string) { this.handled.delivered(reminderId) }
  /** Leaves the broker while a Voice Session is open (the firmware does the same). */
  pause() { this.paused = true; this.drop(); if (this.running) this.setState('paused') }
  resume() {
    if (!this.paused) return
    this.paused = false
    this.backoff = BACKOFF_INITIAL_MS
    if (this.running && this.leader) void this.open()
    else if (this.running) this.setState('standby')
  }
  stop() {
    this.running = false
    this.paused = false
    this.drop()
    this.releaseLock?.()
    this.releaseLock = undefined
    this.leader = false
    this.setState('stopped')
  }

  private elect() {
    const locks = typeof navigator === 'undefined' ? undefined : navigator.locks
    if (!locks) { this.becomeLeader(); return }
    void locks.request(LOCK_NAME, () => new Promise<void>(release => {
      if (!this.running) { release(); return }
      this.releaseLock = release
      this.becomeLeader()
    })).catch(() => { /* lock API failed: this tab stays on standby */ })
  }
  private becomeLeader() {
    this.leader = true
    if (!this.paused) void this.open()
  }

  private drop() {
    clearTimeout(this.retry)
    this.retry = undefined
    this.request?.abort()
    this.request = undefined
    const client = this.client
    this.client = undefined
    if (client) { client.removeAllListeners(); client.on('error', () => {}); client.end(true) }
  }
  private scheduleRetry() {
    if (!this.running || this.paused || !this.leader) return
    clearTimeout(this.retry)
    this.retry = setTimeout(() => void this.open(), this.backoff)
    this.backoff = Math.min(this.backoff * 2, BACKOFF_MAX_MS)
  }

  private async open() {
    if (!this.running || this.paused || !this.leader || this.client) return
    this.setState('connecting')
    const controller = new AbortController()
    this.request = controller
    let credentials: AssistantPushCredentials
    try {
      credentials = await assistantApi.pushCredentials(controller.signal)
    } catch (error) {
      if (controller.signal.aborted) return
      // Push disabled or the assistant not configured: nothing to retry until settings change.
      if (isApiError(error) && [401, 403, 409].includes(error.status)) { this.setState('unavailable'); return }
      this.setState('standby')
      this.scheduleRetry()
      return
    }
    if (controller.signal.aborted || !this.running || this.paused) return
    let brokerUrl: string
    if (/^wss?:\/\//i.test(credentials.endpoint)) {
      brokerUrl = credentials.endpoint
    } else {
      const url = new URL(apiUrl(credentials.endpoint), window.location.origin)
      if (!['http:', 'https:'].includes(url.protocol)) { this.setState('unavailable'); return }
      url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
      brokerUrl = url.toString()
    }
    let client: MqttClient
    try {
      client = await this.connectBroker(brokerUrl, {
        clientId: credentials.client_id,
        username: credentials.username,
        password: credentials.password,
        keepalive: credentials.keepalive,
        clean: true,
        reconnectPeriod: 0,
        connectTimeout: 10000,
        protocolVersion: 4,
      })
    } catch {
      if (controller.signal.aborted) return
      this.setState('standby')
      this.scheduleRetry()
      return
    }
    // Paused or stopped while the mqtt module loaded: drop() already aborted this attempt.
    if (controller.signal.aborted) { client.end(true); return }
    this.client = client
    client.on('connect', () => {
      if (this.client !== client) return
      client.subscribe(credentials.topic, { qos: 1 }, error => {
        if (this.client !== client) return
        if (error) { this.lose(client); return }
        this.backoff = BACKOFF_INITIAL_MS
        this.setState('connected')
      })
    })
    client.on('message', (topic, payload) => {
      if (this.client !== client || topic !== credentials.topic) return
      const signal = parseWakeSignal(payload.toString())
      if (!signal || this.now() >= signal.expires_at) return
      if (this.handled.claim(signal)) this.options.onWake(signal)
    })
    client.on('close', () => this.lose(client))
    client.on('error', () => this.lose(client))
  }
  private lose(client: MqttClient) {
    if (this.client !== client) return
    this.drop()
    if (!this.running || this.paused) return
    this.setState('standby')
    this.scheduleRetry()
  }
}
