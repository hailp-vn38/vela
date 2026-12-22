import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'

import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiModel } from '@/api/types/inference-api'
import { setLocale } from '@/composables/useI18n'

import InferenceApiReferencePage from './InferenceApiReferencePage.vue'

const model: InferenceApiModel = {
  id: 1,
  model_id: 'cx/gpt-6-luna',
  alias: 'smart',
  vendor: 'openai_codex',
  model: 'gpt-6-luna',
  display_name: 'GPT-6 Luna',
  enabled: true,
  tags: ['chat'],
}

async function mountPage(path = '/inference-api/reference') {
  const stub = { template: '<div />' }
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/inference-api', name: 'inference-api', component: stub },
      { path: '/inference-api/reference', name: 'inference-api-reference', component: stub },
      { path: '/inference-api/keys', name: 'inference-api-keys', component: stub },
      { path: '/inference-api/usage', name: 'inference-api-usage', component: stub },
      { path: '/system/settings', component: stub },
    ],
  })
  await router.push(path)
  const wrapper = mount(InferenceApiReferencePage, { global: { plugins: [router] } })
  await flushPromises()
  return wrapper
}

function mockServer(enabled = true, models = [model]) {
  vi.spyOn(inferenceApi, 'status').mockResolvedValue({
    status: { enabled, base_path: '/v1', key_count: 1, model_count: models.length },
  })
  vi.spyOn(inferenceApi, 'listModels').mockResolvedValue({ models })
}

describe('Inference API reference', () => {
  beforeEach(() => {
    setLocale('vi')
    vi.restoreAllMocks()
  })

  it('lists every /v1 route and starts with a chat example for the first exposed model', async () => {
    mockServer()
    const wrapper = await mountPage()

    expect(wrapper.findAll('[data-endpoint] code').map((path) => path.text())).toEqual([
      '/chat/completions', '/responses', '/audio/speech', '/models', '/models/{id}',
    ])
    expect(wrapper.get('[data-snippet]').text()).toContain(`${window.location.origin}/v1/chat/completions`)
    expect(wrapper.get('[data-snippet]').text()).toContain('"model": "smart"')
    expect(wrapper.find('[data-testid="inference-api-disabled-banner"]').exists()).toBe(false)
  })

  it('switches endpoint by link and keeps the chosen language', async () => {
    mockServer()
    const wrapper = await mountPage()
    await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === 'Python')!.trigger('click')
    await wrapper.get('[data-endpoint="speech"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-endpoint-detail]').attributes('data-endpoint-detail')).toBe('speech')
    expect(wrapper.get('[data-endpoint="speech"]').attributes('aria-current')).toBe('true')
    const snippet = wrapper.get('[data-snippet]').text()
    expect(snippet).toContain('client.audio.speech')
    // The server has no mp3 yet, so the example must name a format.
    expect(snippet).toContain('response_format="wav"')
  })

  it('opens the endpoint named in the address', async () => {
    mockServer()
    const wrapper = await mountPage('/inference-api/reference?endpoint=model')
    expect(wrapper.get('[data-snippet]').text()).toContain('/v1/models/smart')
  })

  it('warns while /v1 is off and says what to replace when no model is exposed', async () => {
    mockServer(false, [])
    const wrapper = await mountPage()
    expect(wrapper.get('[data-testid="inference-api-disabled-banner"] a').attributes('href')).toBe('/system/settings')
    expect(wrapper.text()).toContain('Chưa có model chat nào lộ ra')
  })

  it('stays readable when the server cannot be reached', async () => {
    vi.spyOn(inferenceApi, 'status').mockRejectedValue(new Error('offline'))
    vi.spyOn(inferenceApi, 'listModels').mockRejectedValue(new Error('offline'))
    const wrapper = await mountPage()
    expect(wrapper.get('[data-snippet]').text()).toContain('/v1/chat/completions')
    expect(wrapper.get('[data-testid="inference-api-errors"]').text()).toContain('model_not_found')
  })
})
