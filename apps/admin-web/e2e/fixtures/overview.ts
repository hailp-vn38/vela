import type { Page } from '@playwright/test'
import { mockSystemLive } from './system'

const page = (items: unknown[]) => ({ items, total: items.length, page: 1, page_size: 100 })

function provider(id: number, key: string, type: string, name: string, runtime_status = 'ready') {
  return { id, key, name, type, adapter: 'test', config_json: '{}', enabled: 1, revision: 1, created_at: 0, updated_at: 0, runtime_status }
}

/** A workspace in use: `broken` takes away the only TTS provider and leaves the server idle. */
export async function mockOverview(browserPage: Page, options: { broken?: boolean; locale?: 'en' | 'vi' } = {}) {
  const now = new Date().toISOString()
  const providers = [
    provider(1, 'silero', 'vad', 'Silero VAD'),
    provider(2, 'zipformer', 'asr', 'Zipformer 30M Vietnamese'),
    provider(3, 'whisper', 'asr', 'Whisper Turbo'),
    provider(4, 'flash', 'llm', 'Flash Lite'),
    provider(5, 'reasoner', 'llm', 'Reasoner Large'),
    provider(6, 'speaker-tts', 'tts', 'Supertonic Voice', options.broken ? 'unavailable' : 'ready'),
  ]
  const agents = [['home', 'Trợ lý gia đình'], ['news', 'Biên tập viên tin tức'], ['kids', 'Kể chuyện cho bé'], ['office', 'Lễ tân văn phòng']]
    .map(([key, name]) => ({ key, name, description: null, enabled: true, revision: 1 }))
  const devices = [
    ['home', 'Loa phòng khách', 'in_session'], ['home', 'Loa phòng bếp', 'reachable'], ['home', 'Đồng hồ đầu giường', 'offline'],
    ['news', 'Màn hình bàn làm việc', 'in_session'], ['kids', 'Gấu bông', 'reachable'],
  ].map(([agent_key, name, state], id) => ({
    id, device_id: `device-${id}`, agent_key, name, template_key: null, description: null, metadata_json: null,
    memory_mode: 'off', presence: { state, last_seen_at: Date.now() }, enabled: 1, revision: 1,
  }))
  const counts = (input: number, output: number, requests: number, failed = 0) => ({
    requests, failed_requests: failed, usage_unknown: 0, input_tokens: input, output_tokens: output, cached_input_tokens: 0, reasoning_tokens: 0,
  })

  await browserPage.addInitScript(mockSystemLive, {
    v: 1,
    resources: {
      sampled_at: now, sample_interval_ms: 5000,
      system: { cpu_percent: 23.4, logical_cores: 10, memory_total_bytes: 17179869184, memory_used_bytes: 11200000000 },
      process: { pid: 1, cpu_percent: 4.2, rss_bytes: 740000000 },
      storage: { total_bytes: 494384795648, available_bytes: 171000000000 },
    },
    status: {
      checked_at: now, refresh_interval_ms: 15000,
      summary: {
        status: 'ready', version: '0.9.0', uptime_seconds: 273720, database: { enabled: true, status: 'ready' },
        providers: { configured: 6, loaded: options.broken ? 5 : 6, failed: options.broken ? 1 : 0, stale: 0 },
        sessions: { active: options.broken ? 0 : 2 },
      },
    },
    provider_health: { generated_at: 0, entries: { 'llm:flash': {
      provider: { origin: 'database', kind: 'llm', key: 'flash' }, status: 'up', reason: 'ok', checked_at: 0,
      latency_ms: 412, consecutive_failures: 0, source: 'traffic', detail: null,
    } } },
  })
  await browserPage.addInitScript(locale => localStorage.setItem('voice-agent-admin-locale', locale), options.locale ?? 'en')
  await browserPage.route('**/api/admin/**', (route) => {
    const path = new URL(route.request().url()).pathname
    if (path.endsWith('/auth/status')) return route.fulfill({ json: { password_login_enabled: false, must_change_password: false } })
    if (path === '/api/admin/llm-usage') return route.fulfill({ json: { range: '7d', since: 0, until: 0, items: [
      { provider_key: 'flash', provider_id: 4, counts: counts(1_840_000, 212_000, 3120, 7) },
      { provider_key: 'reasoner', provider_id: 5, counts: counts(640_000, 121_000, 288) },
    ] } })
    if (path === '/api/admin/agents') return route.fulfill({ json: page(agents) })
    if (path === '/api/admin/devices') return route.fulfill({ json: page(devices) })
    if (path === '/api/admin/providers') return route.fulfill({ json: page(providers) })
    if (path === '/api/admin/templates') return route.fulfill({ json: page([
      { key: 'warm', name: 'Giọng ấm, trả lời ngắn', description: null, language: 'vi', prompt: '', enabled: true, revision: 1 },
    ]) })
    if (/\/agents\/[^/]+\/templates$/.test(path)) return route.fulfill({ json: { ...page([{ key: 'warm', name: 'Giọng ấm, trả lời ngắn', language: 'vi', enabled: true, is_default: true }]), revision: 1 } })
    if (/\/templates\/[^/]+\/providers$/.test(path)) return route.fulfill({ json: { template_key: 'warm', revision: 1, bindings: { asr: { provider_key: 'zipformer', enabled: true }, llm: { provider_key: 'flash', enabled: true } } } })
    if (path === '/api/admin/notifications') return route.fulfill({ json: { items: [], total: 0, unread_count: 0, page: 1, page_size: 30 } })
    if (path.endsWith('/stream')) return route.fulfill({ contentType: 'text/event-stream', body: '' })
    return route.fulfill({ json: page([]) })
  })
}
