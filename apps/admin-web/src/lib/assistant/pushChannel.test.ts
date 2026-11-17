import { afterEach, describe, expect, it, vi } from 'vitest'
import { HandledSignals, parseWakeSignal } from './pushChannel'

const signal = { v: 1, type: 'wake', id: 'rem-1', at: 1000, expires_at: 5000 }

describe('parseWakeSignal', () => {
  it('accepts a v1 wake signal', () => {
    expect(parseWakeSignal(JSON.stringify(signal))).toEqual({ id: 'rem-1', at: 1000, expires_at: 5000 })
  })
  it.each([
    ['not json', 'nope'],
    ['unknown version', JSON.stringify({ ...signal, v: 2 })],
    ['other type', JSON.stringify({ ...signal, type: 'sync' })],
    ['missing id', JSON.stringify({ ...signal, id: undefined })],
    ['empty id', JSON.stringify({ ...signal, id: '' })],
    ['missing at', JSON.stringify({ ...signal, at: undefined })],
    ['missing expiry', JSON.stringify({ ...signal, expires_at: undefined })],
  ])('rejects %s', (_name, payload) => {
    expect(parseWakeSignal(payload)).toBeNull()
  })
})

describe('HandledSignals', () => {
  const memory = () => {
    const data = new Map<string, string>()
    return { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => { data.set(k, v) } }
  }
  it('claims a signal once and lets a retry with a new `at` through', () => {
    const handled = new HandledSignals(memory())
    expect(handled.claim({ id: 'a', at: 1, expires_at: 9 })).toBe(true)
    expect(handled.claim({ id: 'a', at: 1, expires_at: 9 })).toBe(false)
    expect(handled.claim({ id: 'a', at: 2, expires_at: 9 })).toBe(true)
  })
  it('skips every signal of a Reminder that was already delivered, also in other tabs', () => {
    const storage = memory()
    const handled = new HandledSignals(storage)
    handled.delivered('a')
    expect(handled.claim({ id: 'a', at: 1, expires_at: 9 })).toBe(false)
    expect(new HandledSignals(storage).claim({ id: 'a', at: 2, expires_at: 9 })).toBe(false)
    expect(handled.claim({ id: 'b', at: 1, expires_at: 9 })).toBe(true)
  })
  it('shares handled signals between tabs through storage', () => {
    const storage = memory()
    expect(new HandledSignals(storage).claim({ id: 'a', at: 1, expires_at: 9 })).toBe(true)
    expect(new HandledSignals(storage).claim({ id: 'a', at: 1, expires_at: 9 })).toBe(false)
  })
  it('works without storage', () => {
    const handled = new HandledSignals(undefined)
    expect(handled.claim({ id: 'a', at: 1, expires_at: 9 })).toBe(true)
    expect(handled.claim({ id: 'a', at: 1, expires_at: 9 })).toBe(false)
    vi.restoreAllMocks()
  })
})

describe('PushChannel', () => {
  const credentials = { endpoint: '/mqtt-ws', client_id: 'vela-web-t1', username: 'dev', password: 'pw', keepalive: 60, topic: 'vela/v1/devices/k/signal' }
  afterEach(() => vi.unstubAllGlobals())
  async function setup(extra: { now?: number; endpoint?: string; origin?: string } = {}) {
    vi.resetModules()
    vi.stubGlobal('window', { location: { origin: extra.origin ?? 'https://assistant.example' } })
    vi.doMock('@/api/assistant', () => ({ assistantApi: { pushCredentials: vi.fn().mockResolvedValue({ ...credentials, endpoint: extra.endpoint ?? credentials.endpoint }) } }))
    const { PushChannel, HandledSignals } = await import('./pushChannel')
    const handlers = new Map<string, (...args: any[]) => void>()
    const client = {
      on: (event: string, handler: (...args: any[]) => void) => { handlers.set(event, handler); return client },
      removeAllListeners: vi.fn(),
      end: vi.fn(),
      subscribe: vi.fn((_topic: string, _options: unknown, done: (error?: Error) => void) => done()),
    }
    const connect = vi.fn((_url: string, _options: object) => client as never)
    const woken: Array<{ id: string; at: number }> = []
    const storage = { getItem: () => null, setItem: () => {} }
    const channel = new PushChannel({ connect, onWake: s => woken.push(s), now: () => extra.now ?? 1000, handled: new HandledSignals(storage) })
    return { channel, client, connect, handlers, woken }
  }
  const message = (handlers: Map<string, (...args: any[]) => void>, body: object) =>
    handlers.get('message')!(credentials.topic, Buffer.from(JSON.stringify(body)))

  it('connects with per-tab credentials, subscribes at QoS 1 and wakes once per signal', async () => {
    const { channel, client, connect, handlers, woken } = await setup()
    channel.start()
    await vi.waitFor(() => expect(connect).toHaveBeenCalled())
    expect(connect.mock.calls[0]![0]).toMatch(/^wss?:\/\/.+\/mqtt-ws$/)
    expect(connect.mock.calls[0]![1]).toMatchObject({ clientId: 'vela-web-t1', username: 'dev', password: 'pw', clean: true })
    handlers.get('connect')!()
    expect(client.subscribe).toHaveBeenCalledWith(credentials.topic, { qos: 1 }, expect.any(Function))
    expect(channel.current).toBe('connected')
    const wake = { v: 1, type: 'wake', id: 'r1', at: 1500, expires_at: 9000 }
    message(handlers, wake)
    message(handlers, wake)
    message(handlers, { ...wake, id: 'r2', expires_at: 500 })
    expect(woken).toEqual([{ id: 'r1', at: 1500, expires_at: 9000 }])
    channel.stop()
  })

  it.each([
    ['http:', 'ws://broker.example:8083/mqtt'],
    ['https:', 'wss://broker.example:8884/mqtt'],
  ])('uses an absolute broker endpoint unchanged from a %s page', async (pageProtocol, endpoint) => {
    const origin = `${pageProtocol}//assistant.example`
    const { channel, connect } = await setup({ endpoint, origin })
    channel.start()
    await vi.waitFor(() => expect(connect).toHaveBeenCalled())
    expect(connect.mock.calls[0]![0]).toBe(endpoint)
    channel.stop()
  })

  it.each([
    ['http:', 'ws://assistant.example/mqtt-ws'],
    ['https:', 'wss://assistant.example/mqtt-ws'],
  ])('keeps the same-origin proxy for a %s page', async (pageProtocol, expected) => {
    const origin = `${pageProtocol}//assistant.example`
    const { channel, connect } = await setup({ origin })
    channel.start()
    await vi.waitFor(() => expect(connect).toHaveBeenCalled())
    expect(connect.mock.calls[0]![0]).toBe(expected)
    channel.stop()
  })

  it('leaves the broker while paused and reconnects on resume', async () => {
    const { channel, client, connect } = await setup()
    channel.start()
    await vi.waitFor(() => expect(connect).toHaveBeenCalledTimes(1))
    channel.pause()
    expect(client.end).toHaveBeenCalled()
    expect(channel.current).toBe('paused')
    channel.resume()
    await vi.waitFor(() => expect(connect).toHaveBeenCalledTimes(2))
    channel.stop()
  })
})
