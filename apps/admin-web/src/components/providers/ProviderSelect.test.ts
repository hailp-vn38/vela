import { mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { HealthEntry } from '@/api/types/providers'
import { setLocale } from '@/composables/useI18n'

const mocks = vi.hoisted(() => ({
  healthOf: vi.fn(),
  isSelectable: vi.fn(),
  checkNow: vi.fn(),
}))

vi.mock('@/composables/useProviderHealth', () => ({
  useProviderHealth: () => ({
    healthOf: mocks.healthOf,
    isSelectable: mocks.isSelectable,
    checkNow: mocks.checkNow,
    snapshot: { value: null },
  }),
}))

import ProviderSelect from './ProviderSelect.vue'

const options = [
  { id: 'up', name: 'Up provider', adapter: 'openai', type: 'llm' },
  { id: 'degraded', name: 'Degraded provider', adapter: 'openai', type: 'llm' },
  { id: 'unknown', name: 'Unknown provider', adapter: 'local', type: 'llm' },
  { id: 'down', name: 'Down provider', adapter: 'openai', type: 'llm' },
  { id: 'disabled', name: 'Disabled provider', adapter: 'local', type: 'llm' },
]

function health(key: string, status: HealthEntry['status'], reason: HealthEntry['reason']): HealthEntry {
  return {
    provider: { origin: 'database', kind: 'llm', key },
    status,
    reason,
    checked_at: 1_794_859_200_000,
    latency_ms: 42,
    consecutive_failures: status === 'down' ? 2 : 0,
    source: 'probe',
    detail: null,
  }
}

function setHealth() {
  const entries: Record<string, HealthEntry> = {
    up: health('up', 'up', 'ok'),
    degraded: health('degraded', 'degraded', 'rate_limited'),
    down: health('down', 'down', 'unreachable'),
    disabled: health('disabled', 'unknown', 'disabled'),
  }
  mocks.healthOf.mockImplementation((key) => entries[key] ?? null)
  mocks.isSelectable.mockImplementation((key) => !['down', 'disabled'].includes(key))
}

describe('ProviderSelect', () => {
  beforeEach(() => {
    setLocale('en')
    setHealth()
    mocks.checkNow.mockReset()
  })

  it('hides Down and disabled options while retaining Degraded and Unknown choices', () => {
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: null, options, valueKey: 'id' },
    })
    const values = wrapper.findAll('option').map((option) => option.attributes('value'))
    expect(values).toContain('degraded')
    expect(values).toContain('unknown')
    expect(values).not.toContain('down')
    expect(values).not.toContain('disabled')
    expect(wrapper.find('[data-health="degraded"]').exists()).toBe(true)
  })

  it('keeps a selected Down value visible and shows a warning below the select', () => {
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: 'down', options, valueKey: 'id' },
    })
    expect(wrapper.find('select').element.value).toBe('down')
    expect(wrapper.find('option[value="down"]').exists()).toBe(true)
    expect(wrapper.find('[role="alert"]').text()).toContain('Down provider')
  })

  it('can reveal all inactive providers', async () => {
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: null, options, valueKey: 'id' },
    })
    await wrapper.get('input[type="checkbox"]').setValue(true)
    expect(wrapper.find('option[value="down"]').exists()).toBe(true)
    expect(wrapper.find('option[value="disabled"]').exists()).toBe(true)
  })

  it('shows reason, checked time, and latency in the option tooltip', () => {
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: null, options, valueKey: 'id' },
    })
    const title = wrapper.get('option[value="degraded"]').attributes('title')
    expect(title).toContain('rate limited')
    expect(title).toContain('Checked')
    expect(title).toContain('42 ms')
  })

  it('emits v-model updates when an active option is selected', async () => {
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: null, options, valueKey: 'id' },
    })
    await wrapper.get('select').setValue('up')
    expect(wrapper.emitted('update:modelValue')).toEqual([['up']])
  })

  it('says why a saved gateway choice cannot be used', () => {
    const gatewayOptions = [
      { id: 'gw-off', name: 'Claude', model: 'claude-x', tags: ['chat'], source: 'gateway', disabled: true },
      { id: 'gw-tag', name: 'Codex', tags: ['vision'], source: 'gateway', missing_tags: ['chat'] },
    ]
    const wrapper = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: 'gw-off', options: gatewayOptions, valueKey: 'id' },
    })
    expect(wrapper.get('option[value="gw-off"]').text()).toContain('Claude (claude-x) [chat] · gateway · disabled')
    expect(wrapper.get('option[value="gw-off"]').attributes('disabled')).toBeDefined()

    wrapper.unmount()
    const missing = mount(ProviderSelect, {
      props: { kind: 'llm', modelValue: 'gw-tag', options: gatewayOptions, valueKey: 'id' },
    })
    expect(missing.get('option[value="gw-tag"]').text()).toContain('Codex [vision] · gateway · missing tag chat')
  })
})
