import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { setLocale } from '@/composables/useI18n'
import type { ProviderInstance } from '@/domain/admin'

const api = vi.hoisted(() => ({ list: vi.fn(), set: vi.fn(), clear: vi.fn() }))
vi.mock('@/api/provider-defaults', () => ({ providerDefaultsApi: api }))
vi.mock('@/composables/useProviderHealth', () => ({
  useProviderHealth: () => ({
    healthOf: () => undefined,
    isSelectable: () => true,
    checkNow: vi.fn(),
    snapshot: { value: null },
  }),
}))

import ServerProviderDefaults from './ServerProviderDefaults.vue'

const provider = (id: string, type: ProviderInstance['type'], status: ProviderInstance['status'] = 'ready') =>
  ({ id, name: id, type, adapter: 'edge_tts', model: '', description: '', status }) as ProviderInstance

const items = [
  { type: 'vad', provider_key: null, config_default: 'config:vad:silero' },
  { type: 'asr', provider_key: null, config_default: null },
  { type: 'llm', provider_key: null, config_default: null },
  { type: 'tts', provider_key: 'tts-a', config_default: null },
]

describe('ServerProviderDefaults', () => {
  beforeEach(() => {
    setLocale('en')
    api.list.mockReset().mockResolvedValue(items)
    api.set.mockReset().mockResolvedValue(undefined)
    api.clear.mockReset().mockResolvedValue(undefined)
  })

  it('shows each type, the config fallback and only enabled providers of that type', async () => {
    const wrapper = mount(ServerProviderDefaults, {
      props: { providers: [provider('tts-a', 'tts'), provider('tts-off', 'tts', 'disabled'), provider('asr-a', 'asr')] },
    })
    await flushPromises()
    expect(wrapper.findAll('[data-default-type]')).toHaveLength(4)
    expect(wrapper.find('[data-default-type="vad"]').text()).toContain('Config file: config:vad:silero')
    const tts = wrapper.findAllComponents({ name: 'ProviderSelect' })[3]!
    expect(tts.props('options').map((option: { id: string }) => option.id)).toEqual(['tts-a'])
    expect(tts.props('modelValue')).toBe('tts-a')
  })

  it('stores a choice and clears it back to the config fallback', async () => {
    const wrapper = mount(ServerProviderDefaults, { props: { providers: [provider('asr-a', 'asr')] } })
    await flushPromises()
    const selects = wrapper.findAllComponents({ name: 'ProviderSelect' })
    selects[1]!.vm.$emit('update:modelValue', 'asr-a')
    await flushPromises()
    expect(api.set).toHaveBeenCalledWith('asr', 'asr-a')
    selects[3]!.vm.$emit('update:modelValue', '')
    await flushPromises()
    expect(api.clear).toHaveBeenCalledWith('tts')
    expect(api.list).toHaveBeenCalledTimes(3)
  })
})
