import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'

import type { HealthEntry } from '@/api/types/providers'
import ProviderCatalogCard from './ProviderCatalogCard.vue'

const health: HealthEntry = {
  provider: { origin: 'database', kind: 'llm', key: 'llm_primary' },
  status: 'degraded',
  reason: 'rate_limited',
  checked_at: null,
  latency_ms: null,
  consecutive_failures: 0,
  source: 'probe',
  detail: null,
}

const provider = {
  id: 'llm_primary',
  name: 'Primary model',
  type: 'llm' as const,
  adapter: 'openai',
  model: 'gpt-test',
  description: '',
  status: 'ready' as const,
}

it('emits one ping request and disables Ping while a check is running', async () => {
  const wrapper = mount(ProviderCatalogCard, {
    props: { provider, usage: [], health, checking: false },
  })
  await wrapper.get('[data-provider-ping]').trigger('click')
  expect(wrapper.emitted('ping')).toHaveLength(1)
  await wrapper.setProps({ checking: true })
  expect(wrapper.get('[data-provider-ping]').attributes('disabled')).toBeDefined()
})

it('shows the 24-hour token and request summary only for LLM providers', () => {
  const wrapper = mount(ProviderCatalogCard, {
    props: {
      provider,
      usage: [],
      health,
      usageSummary: { requests: 3, input_tokens: 120, output_tokens: 30 },
    },
  })
  expect(wrapper.text()).toContain('24h: 150 tokens · 3 req')

  const nonLlm = mount(ProviderCatalogCard, {
    props: {
      provider: { ...provider, id: 'tts_main', name: 'TTS', type: 'tts' as const },
      usage: [],
      health,
      usageSummary: { requests: 3, input_tokens: 120, output_tokens: 30 },
    },
  })
  expect(nonLlm.text()).not.toContain('24h:')
})
