import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'

import { llmGatewayApi } from '@/api/llm-gateway'
import type { GatewayPoolDetailView, GatewayVendorInfo } from '@/api/types/llm-gateway'
import { setLocale } from '@/composables/useI18n'

import LlmGatewayModelEditorPage from './LlmGatewayModelEditorPage.vue'

const sampleVendors: GatewayVendorInfo[] = [
  {
    vendor: 'openai_codex',
    display_name: 'OpenAI Codex (ChatGPT)',
    login_mode: 'pkce',
    default_base_url: 'https://chatgpt.com/backend-api/codex',
    pool_binding: 'pool:openai_codex',
    total_accounts: 0,
    active_accounts: 0,
    cooling_down_accounts: 0,
    model_count: 0,
    models: [],
  },
]

const samplePoolDetail: GatewayPoolDetailView = {
  vendor: 'openai_codex',
  display_name: 'OpenAI Codex (ChatGPT)',
  login_mode: 'pkce',
  default_base_url: 'https://chatgpt.com/backend-api/codex',
  pool_binding: 'pool:openai_codex',
  total_accounts: 0,
  active_accounts: 0,
  cooling_down_accounts: 0,
  reauth_required_accounts: 0,
  disabled_accounts: 0,
  accounts: [],
  models: [],
  preset_models: [
    {
      model: 'gpt-5.6-terra',
      display_name: 'GPT-5.6 Terra (Codex)',
      tags: ['chat', 'reasoning', 'vision'],
      supports_reasoning_effort: true,
      default_max_tokens: 128000,
      default_context_limit_tokens: 1050000,
      default_reasoning_effort: 'high',
      default_timeout_ms: 90000,
    },
  ],
}

function makeRouter() {
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/llm-gateway/models', name: 'llm-gateway-models', component: { template: '<div />' } },
      {
        path: '/llm-gateway/models/new',
        name: 'llm-gateway-model-create',
        component: LlmGatewayModelEditorPage,
      },
    ],
  })
}

async function mountCreate(query: Record<string, string> = {}) {
  const router = makeRouter()
  await router.push({ name: 'llm-gateway-model-create', query: { vendor: 'openai_codex', ...query } })
  await router.isReady()
  const wrapper = mount(LlmGatewayModelEditorPage, {
    global: { plugins: [router], stubs: { Teleport: true } },
  })
  await flushPromises()
  return wrapper
}

describe('LlmGatewayModelEditorPage: tags of a model outside the presets', () => {
  beforeEach(() => {
    setLocale('en')
    vi.restoreAllMocks()
    vi.spyOn(llmGatewayApi, 'listVendors').mockResolvedValue({ vendors: sampleVendors })
    vi.spyOn(llmGatewayApi, 'getPoolDetail').mockResolvedValue({ pool: samplePoolDetail })
  })

  it('locks Save for a model outside the presets until its tags are confirmed', async () => {
    const createModel = vi.spyOn(llmGatewayApi, 'createModel').mockResolvedValue({
      model: {} as never,
    })
    const wrapper = await mountCreate()
    await wrapper.get('[data-testid="pool-model-id-input"]').setValue('gpt-custom')
    await flushPromises()

    expect(wrapper.find('[data-tags-warning]').exists()).toBe(true)
    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeDefined()
    expect(wrapper.get('[data-testid="pool-model-submit"]').attributes('disabled')).toBeDefined()

    await wrapper.get('[data-testid="pool-model-form"]').trigger('submit')
    await flushPromises()
    expect(createModel).not.toHaveBeenCalled()

    await wrapper.get('[data-tags-confirm]').setValue(true)
    await flushPromises()
    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeUndefined()

    await wrapper.get('[data-testid="pool-model-form"]').trigger('submit')
    await flushPromises()
    expect(createModel).toHaveBeenCalledWith(
      expect.objectContaining({ model_ref: 'openai_codex/gpt-custom', tags: ['chat'] }),
    )
    wrapper.unmount()
  })

  it('unlocks Save as soon as a tag is toggled', async () => {
    const wrapper = await mountCreate()
    await wrapper.get('[data-testid="pool-model-id-input"]').setValue('gpt-custom')
    await flushPromises()

    await wrapper.get('[data-tag-option="vision"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })

  it('locks Save again when the model ID changes after its tags were confirmed', async () => {
    const createModel = vi.spyOn(llmGatewayApi, 'createModel').mockResolvedValue({
      model: {} as never,
    })
    const wrapper = await mountCreate()
    await wrapper.get('[data-testid="pool-model-id-input"]').setValue('gpt-custom')
    await flushPromises()
    await wrapper.get('[data-tags-confirm]').setValue(true)
    await flushPromises()
    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeUndefined()

    await wrapper.get('[data-testid="pool-model-id-input"]').setValue('gpt-other')
    await flushPromises()

    expect(wrapper.find('[data-tags-warning]').exists()).toBe(true)
    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeDefined()
    await wrapper.get('[data-testid="pool-model-form"]').trigger('submit')
    await flushPromises()
    expect(createModel).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('saves a preset model at once, without asking for its tags', async () => {
    const createModel = vi.spyOn(llmGatewayApi, 'createModel').mockResolvedValue({
      model: {} as never,
    })
    const wrapper = await mountCreate({ preset: 'gpt-5.6-terra' })

    expect(wrapper.find('[data-tags-warning]').exists()).toBe(false)
    expect(wrapper.get('[data-action="save-model"]').attributes('disabled')).toBeUndefined()
    await wrapper.get('[data-testid="pool-model-form"]').trigger('submit')
    await flushPromises()
    expect(createModel).toHaveBeenCalledWith(
      expect.objectContaining({ model_ref: 'openai_codex/gpt-5.6-terra' }),
    )
    wrapper.unmount()
  })
})
