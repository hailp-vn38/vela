import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '@/api/errors'
import { systemSettingsApi, type SystemSettings } from '@/api/system-settings'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import { setLocale } from '@/composables/useI18n'
import SystemSettingsPage from './SystemSettingsPage.vue'

vi.mock('@/api/system-settings', () => ({ systemSettingsApi: { get: vi.fn(), save: vi.fn(), restart: vi.fn(), bootId: vi.fn() } }))

function stored(): SystemSettings {
  return {
    boot_id: 'old',
    revision: 4,
    settings: {
      conversation: { max_history_messages: 40, max_tool_result_chars: 12000, max_calls_per_round: 8, max_rounds_per_turn: 4, tool_execution_budget_ms: 30000, result_delivery: 'llm_then_tts', tool_policy: [] },
      speaker: { similarity_threshold: 0.5, min_clip_ms: 2000, max_clip_ms: 10000, min_speech_ms: 1800 },
      device_enrollment: { enabled: false, transport: 'websocket', code_ttl_seconds: 600 },
      device_push: { enabled: false, endpoint: '', broker_url: '', broker_username: '', client_username: '', web_endpoint: '/mqtt-ws', keepalive_seconds: 60, presence_interval_seconds: 60 },
      browser: { crawl: '', site_auth: '', news: '' },
      history: { enabled: false, retention_days: 30 },
      features: { inference_api: false, vision: false, system_mcp: false, memory: false, wiki: false, orchestrator: false },
    },
    broker_password: { set: true, from_environment: false },
    client_password: { set: false, from_environment: true },
    restart_sections: [],
    rejected_sections: [],
  }
}

async function page() {
  const wrapper = mount(SystemSettingsPage, { global: { stubs: { SystemPageHeader: true } } })
  await flushPromises()
  const section = (id: string) => wrapper.get(`[data-settings-section="${id}"]`)
  return { wrapper, section }
}

describe('SystemSettingsPage', () => {
  beforeEach(() => {
    setLocale('en')
    vi.clearAllMocks()
    vi.mocked(systemSettingsApi.get).mockResolvedValue(stored())
  })

  it('saves one section and keeps unsaved edits in the others', async () => {
    const { wrapper, section } = await page()
    await section('history').get('input[type="checkbox"]').setValue(true)
    await section('features').get('[data-feature="memory"] input').setValue(true)

    const after = stored()
    after.revision = 5
    after.settings.features.memory = true
    after.restart_sections = ['features']
    vi.mocked(systemSettingsApi.save).mockResolvedValue(after)
    await section('features').get('form').trigger('submit')
    await flushPromises()

    expect(systemSettingsApi.save).toHaveBeenCalledWith('features', after.settings.features, 4, {})
    expect(wrapper.get('[data-testid="settings-restart"]').text()).toContain('Server features')
    expect(section('features').get('button[type="submit"]').attributes('disabled')).toBeDefined()
    expect((section('history').get('input[type="checkbox"]').element as HTMLInputElement).checked).toBe(true)
    wrapper.unmount()
  })

  it('shows milliseconds as seconds and saves them back as milliseconds', async () => {
    const { wrapper, section } = await page()
    const clip = section('speaker').findAll('input')[2]!
    expect((clip.element as HTMLInputElement).value).toBe('2')
    await clip.setValue('2.5')
    vi.mocked(systemSettingsApi.save).mockResolvedValue(stored())
    await section('speaker').get('form').trigger('submit')
    expect(systemSettingsApi.save).toHaveBeenCalledWith('speaker', expect.objectContaining({ min_clip_ms: 2500 }), 4, {})
    wrapper.unmount()
  })

  it('sends only a typed password, and locks one the environment sets', async () => {
    const { wrapper, section } = await page()
    const [broker, client] = section('device_push').findAll('input[type="password"]')
    expect(client!.attributes('disabled')).toBeDefined()
    await broker!.setValue('new-secret')
    vi.mocked(systemSettingsApi.save).mockResolvedValue(stored())
    await section('device_push').get('form').trigger('submit')
    await flushPromises()
    expect(systemSettingsApi.save).toHaveBeenCalledWith('device_push', stored().settings.device_push, 4, { broker_password: 'new-secret' })
    expect((broker!.element as HTMLInputElement).value).toBe('')
    wrapper.unmount()
  })

  it('restarts after a confirmation, waits for the new server and keeps unsaved edits', async () => {
    const waiting = stored()
    waiting.restart_sections = ['features']
    vi.mocked(systemSettingsApi.get).mockResolvedValueOnce(waiting)
    const { wrapper, section } = await page()
    await section('history').get('input[type="checkbox"]').setValue(true)
    await wrapper.get('[data-testid="settings-restart"] button').trigger('click')
    expect(systemSettingsApi.restart).not.toHaveBeenCalled()

    vi.useFakeTimers()
    try {
      // Still the old server, then nothing, then the new one.
      vi.mocked(systemSettingsApi.bootId).mockResolvedValueOnce('old').mockResolvedValueOnce(undefined).mockResolvedValueOnce('new')
      wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
      await vi.advanceTimersByTimeAsync(2000)
      expect(systemSettingsApi.restart).toHaveBeenCalledOnce()
      expect(systemSettingsApi.get).toHaveBeenCalledOnce()
      await vi.advanceTimersByTimeAsync(1000)
    } finally {
      vi.useRealTimers()
    }
    expect(systemSettingsApi.get).toHaveBeenCalledTimes(2)
    expect(wrapper.find('[data-testid="settings-restart"]').exists()).toBe(false)
    expect((section('history').get('input[type="checkbox"]').element as HTMLInputElement).checked).toBe(true)
    wrapper.unmount()
  })

  it('keeps the edit and says why the server refused it', async () => {
    const { wrapper, section } = await page()
    await section('browser').findAll('input')[0]!.setValue('http://a:1')
    vi.mocked(systemSettingsApi.save).mockRejectedValue(new ApiError('x', 400, 'settings_invalid', undefined, undefined, 'must use different endpoints'))
    await section('browser').get('form').trigger('submit')
    await flushPromises()
    expect(section('browser').get('[role="alert"]').text()).toContain('must use different endpoints')
    expect((section('browser').findAll('input')[0]!.element as HTMLInputElement).value).toBe('http://a:1')
    wrapper.unmount()
  })
})
