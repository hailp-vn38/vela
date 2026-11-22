import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'

import { ApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiKey, InferenceApiModel, InferenceApiStatus } from '@/api/types/inference-api'
import { setLocale } from '@/composables/useI18n'

import InferenceApiPage from './InferenceApiPage.vue'

const enabledStatus: InferenceApiStatus = { enabled: true, base_path: '/v1', key_count: 1, model_count: 1 }

const codexModel: InferenceApiModel = {
  model_id: 'openai_codex/gpt-5.3-codex',
  alias: null,
  vendor: 'openai_codex',
  model: 'gpt-5.3-codex',
  provider_key: 'llm_codex_pool_1',
  display_name: 'GPT-5.3 Codex',
  enabled: true,
  tags: ['chat', 'reasoning'],
}

const sampleKey: InferenceApiKey = {
  id: 'key_1',
  name: 'Cursor',
  key_prefix: 'vela-sk-AbCd',
  enabled: true,
  revision: 1,
  created_at: 1793000000,
  updated_at: 1793000000,
  last_used_at: null,
  revoked_at: null,
}

const sampleUsage = {
  usage: {
    range: '24h' as const,
    bucket: 'hour' as const,
    totals: {
      requests: 42,
      failures: 0,
      unknown_usage: 0,
      input_tokens: 0,
      output_tokens: 0,
      cached_input_tokens: 0,
      reasoning_tokens: 0,
    },
    series: [],
    by_key: [],
    by_model: [],
  },
}

function makeRouter() {
  const stub = { template: '<div />' }
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/inference-api', name: 'inference-api', component: InferenceApiPage },
      { path: '/inference-api/keys', name: 'inference-api-keys', component: stub },
      { path: '/inference-api/usage', name: 'inference-api-usage', component: stub },
      { path: '/llm-gateway/pools', name: 'llm-gateway-pools', component: stub },
      { path: '/llm-gateway/models/new', name: 'llm-gateway-model-create', component: stub },
      { path: '/llm-gateway/models/:providerKey', name: 'llm-gateway-model', component: stub },
    ],
  })
}

async function mountPage(path = '/inference-api') {
  const router = makeRouter()
  await router.push(path)
  await router.isReady()
  const wrapper = mount(InferenceApiPage, {
    global: { plugins: [router], stubs: { Teleport: true } },
  })
  await flushPromises()
  return { wrapper, router }
}

function mockLoaded(overrides: { status?: InferenceApiStatus; models?: InferenceApiModel[] } = {}) {
  vi.spyOn(inferenceApi, 'status').mockResolvedValue({ status: overrides.status ?? enabledStatus })
  vi.spyOn(inferenceApi, 'listModels').mockResolvedValue({ models: overrides.models ?? [codexModel] })
  vi.spyOn(inferenceApi, 'listKeys').mockResolvedValue({ keys: [sampleKey] })
  vi.spyOn(inferenceApi, 'usage').mockResolvedValue(sampleUsage)
}

describe('Inference API overview', () => {
  beforeEach(() => {
    setLocale('vi')
    vi.restoreAllMocks()
  })

  it('shows a skeleton while the overview loads', async () => {
    vi.spyOn(inferenceApi, 'status').mockReturnValue(new Promise(() => {}))
    vi.spyOn(inferenceApi, 'listModels').mockReturnValue(new Promise(() => {}))
    vi.spyOn(inferenceApi, 'listKeys').mockReturnValue(new Promise(() => {}))
    vi.spyOn(inferenceApi, 'usage').mockReturnValue(new Promise(() => {}))

    const { wrapper } = await mountPage()

    expect(wrapper.get('[data-inference-api-skeleton]').attributes('aria-busy')).toBe('true')
    expect(wrapper.findAll('[data-inference-api-skeleton] .card-shimmer').length).toBeGreaterThan(0)
    wrapper.unmount()
  })

  it('renders hero stats, base URL and quickstart snippets built from the first alias or model id', async () => {
    mockLoaded()
    const { wrapper } = await mountPage()

    const base = `${window.location.origin}/v1`
    expect(wrapper.get('[data-testid="inference-api-base-url"]').text()).toContain(base)
    expect(wrapper.text()).toContain('42')
    expect(wrapper.get('[data-quickstart="curl"]').text()).toContain(`${base}/chat/completions`)
    expect(wrapper.get('[data-quickstart="curl"]').text()).toContain('$INFERENCE_API_KEY')
    expect(wrapper.get('[data-quickstart="curl"]').text()).toContain('openai_codex/gpt-5.3-codex')

    await wrapper.findAll('[role="tab"]').find((tab) => tab.text() === 'Python')!.trigger('click')
    expect(wrapper.get('[data-quickstart="python"]').text()).toContain('from openai import OpenAI')
    expect(wrapper.get('[data-quickstart="python"]').text()).toContain(`base_url="${base}"`)
    wrapper.unmount()
  })

  it('shows the disabled banner with the config snippet only while the API is off', async () => {
    mockLoaded({ status: { ...enabledStatus, enabled: false } })
    const off = await mountPage()
    expect(off.wrapper.get('[data-testid="inference-api-disabled-banner"]').text()).toContain(
      'inference_api_enabled = true',
    )
    off.wrapper.unmount()

    mockLoaded()
    const on = await mountPage()
    expect(on.wrapper.find('[data-testid="inference-api-disabled-banner"]').exists()).toBe(false)
    on.wrapper.unmount()
  })

  it('shows an empty state that leads to LLM Gateway when no model is exposed', async () => {
    mockLoaded({ models: [] })
    const { wrapper, router } = await mountPage()

    expect(wrapper.text()).toContain('Chưa có Pool Model nào lộ ra')
    await wrapper.get('[data-action="add-pool-model"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.name).toBe('llm-gateway-model-create')
    wrapper.unmount()
  })

  it('copies the base URL and confirms with the Copied state', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    mockLoaded()
    const { wrapper } = await mountPage()

    await wrapper.get('[data-testid="inference-api-base-url"] + button').trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/v1`)
    expect(wrapper.get('[data-testid="inference-api-base-url"] + button').text()).toContain('Đã copy')
    wrapper.unmount()
  })

  it('shows an error panel with retry when loading fails, and reloads on retry', async () => {
    const status = vi
      .spyOn(inferenceApi, 'status')
      .mockRejectedValueOnce(new ApiError('API request failed: internal_error', 500, 'internal_error'))
      .mockResolvedValue({ status: enabledStatus })
    vi.spyOn(inferenceApi, 'listModels').mockResolvedValue({ models: [codexModel] })
    vi.spyOn(inferenceApi, 'listKeys').mockResolvedValue({ keys: [sampleKey] })
    vi.spyOn(inferenceApi, 'usage').mockResolvedValue(sampleUsage)

    const { wrapper } = await mountPage()
    expect(wrapper.find('[data-testid="inference-api-error"]').exists()).toBe(true)
    expect(wrapper.find('[data-quickstart="curl"]').exists()).toBe(false)

    await wrapper.get('[data-testid="inference-api-error"] button').trigger('click')
    await flushPromises()
    expect(status).toHaveBeenCalledTimes(2)
    expect(wrapper.find('[data-testid="inference-api-error"]').exists()).toBe(false)
    expect(wrapper.find('[data-quickstart="curl"]').exists()).toBe(true)
    wrapper.unmount()
  })

  describe('inline alias editing', () => {
    it('validates the draft, lowercases it and saves on Enter', async () => {
      mockLoaded()
      const setAlias = vi.spyOn(inferenceApi, 'setAlias').mockResolvedValue({
        model: { ...codexModel, alias: 'smart' },
      })
      const { wrapper } = await mountPage()

      await wrapper.get('[data-action="set-alias"][data-provider-key="llm_codex_pool_1"]').trigger('click')
      const input = wrapper.get('[data-alias-input]')

      await input.setValue('Bad Alias!')
      expect(wrapper.get('[data-alias-input]').element).toBeInstanceOf(HTMLInputElement)
      expect((wrapper.get('[data-alias-input]').element as HTMLInputElement).value).toBe('bad alias!')
      expect(wrapper.get('[data-alias-error]').text()).toContain('a-z')
      expect(wrapper.get('[data-action="save-alias"]').attributes('disabled')).toBeDefined()

      await wrapper.get('[data-alias-input]').setValue('smart')
      expect(wrapper.find('[data-alias-error]').exists()).toBe(false)
      await wrapper.get('[data-alias-input]').trigger('keydown', { key: 'Enter' })
      await flushPromises()

      expect(setAlias).toHaveBeenCalledWith('llm_codex_pool_1', 'smart')
      expect(wrapper.find('[data-alias-input]').exists()).toBe(false)
      expect(wrapper.get('[data-alias-chip="llm_codex_pool_1"]').text()).toContain('smart')
      wrapper.unmount()
    })

    it('shows an alias conflict in place and keeps the editor open', async () => {
      mockLoaded()
      vi.spyOn(inferenceApi, 'setAlias').mockRejectedValue(
        new ApiError('API request failed: alias_conflict', 409, 'alias_conflict'),
      )
      const { wrapper } = await mountPage()

      await wrapper.get('[data-action="set-alias"][data-provider-key="llm_codex_pool_1"]').trigger('click')
      await wrapper.get('[data-alias-input]').setValue('smart')
      await wrapper.get('[data-alias-input]').trigger('keydown', { key: 'Enter' })
      await flushPromises()

      expect(wrapper.get('[data-alias-error]').text()).toContain('Alias này đã được dùng.')
      expect(wrapper.find('[data-alias-input]').exists()).toBe(true)
      wrapper.unmount()
    })

    it('cancels the editor on Escape without saving', async () => {
      mockLoaded()
      const setAlias = vi.spyOn(inferenceApi, 'setAlias')
      const { wrapper } = await mountPage()

      await wrapper.get('[data-action="set-alias"][data-provider-key="llm_codex_pool_1"]').trigger('click')
      await wrapper.get('[data-alias-input]').setValue('smart')
      await wrapper.get('[data-alias-input]').trigger('keydown', { key: 'Escape' })

      expect(setAlias).not.toHaveBeenCalled()
      expect(wrapper.find('[data-alias-input]').exists()).toBe(false)
      wrapper.unmount()
    })
  })

  it('removes an alias only after the confirmation dialog', async () => {
    mockLoaded({ models: [{ ...codexModel, alias: 'smart' }] })
    const deleteAlias = vi.spyOn(inferenceApi, 'deleteAlias').mockResolvedValue(undefined)
    const { wrapper } = await mountPage()

    await wrapper.get('[data-model-actions="llm_codex_pool_1"] button').trigger('click')
    await wrapper.get('[data-action="remove-alias"]').trigger('click')
    expect(deleteAlias).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('smart')

    const confirm = wrapper.findAll('button').find((b) => b.text() === 'Xoá alias' && !b.attributes('data-action'))
    expect(confirm).toBeDefined()
    await confirm!.trigger('click')
    await flushPromises()
    expect(deleteAlias).toHaveBeenCalledWith('llm_codex_pool_1')
    expect(wrapper.find('[data-alias-chip="llm_codex_pool_1"]').exists()).toBe(false)
    wrapper.unmount()
  })
})

describe('Inference API overview create key', () => {
  beforeEach(() => {
    setLocale('vi')
    vi.restoreAllMocks()
  })

  it('opens the create modal on the overview, reveals the secret, then goes to the Keys page', async () => {
    mockLoaded()
    const createKey = vi.spyOn(inferenceApi, 'createKey').mockResolvedValue({
      key: { ...sampleKey, id: 'key_2', name: 'cursor-laptop' },
      secret: 'vela-sk-OverviewSecret',
    })
    const { wrapper, router } = await mountPage()

    await wrapper.get('[data-action="create-key"]').trigger('click')
    expect(wrapper.find('[data-testid="create-key-modal"]').exists()).toBe(true)
    expect(router.currentRoute.value.name).toBe('inference-api')

    await wrapper.get('[data-input="key-name"]').setValue('cursor-laptop')
    await wrapper.get('#create-key-form').trigger('submit')
    await flushPromises()

    expect(createKey).toHaveBeenCalledWith({ name: 'cursor-laptop' })
    expect((wrapper.get('[data-secret-input]').element as HTMLInputElement).value).toBe('vela-sk-OverviewSecret')

    wrapper.findComponent({ name: 'SecretRevealModal' }).vm.$emit('close')
    await flushPromises()
    expect(router.currentRoute.value.name).toBe('inference-api-keys')
  })
})
