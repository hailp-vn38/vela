import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { reactive } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import ProviderDetailPage from './ProviderDetailPage.vue'
import ProviderFormModal from '@/components/admin/ProviderFormModal.vue'
import ProviderConfigEditor from '@/components/providers/ProviderConfigEditor.vue'
import { Badge } from '@/components/ui/badge'

enableAutoUnmount(afterEach)

const route = reactive({ params: { key: 'llm_primary' } })
const { push, replace } = vi.hoisted(() => ({ push: vi.fn(), replace: vi.fn() }))
vi.mock('vue-router', () => ({
  useRoute: () => route,
  useRouter: () => ({ push, replace }),
  RouterLink: { props: ['to'], template: '<a :data-to="JSON.stringify(to)"><slot /></a>' },
}))
const api = vi.hoisted(() => ({
  get: vi.fn(),
  templates: vi.fn(),
  prepare: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  testLlm: vi.fn(),
  testAsr: vi.fn(),
  testVad: vi.fn(),
  testTts: vi.fn(),
}))
vi.mock('@/api/providers', () => ({ providersApi: api }))
const adapters = vi.hoisted(() => ({ get: vi.fn() }))
const usageApi = vi.hoisted(() => ({
  providerUsage: vi.fn(async () => ({ totals: { requests: 2, failed_requests: 0, usage_unknown: 1, input_tokens: 123, output_tokens: 45, cached_input_tokens: 0, reasoning_tokens: 0 }, series: [], by_model: [{ model: 'gpt-test', counts: { requests: 2, failed_requests: 0, usage_unknown: 1, input_tokens: 123, output_tokens: 45, cached_input_tokens: 0, reasoning_tokens: 0 } }], by_source: [] })),
}))
vi.mock('@/api/llm-usage', () => ({ llmUsageApi: usageApi }))
vi.mock('@/api/llm-gateway', () => ({
  llmGatewayApi: { listModels: vi.fn(async () => ({ models: [{ id: 7, model_ref: 'cx/gpt-6-luna' }] })) },
}))
vi.mock('@/api/provider-adapters', () => ({ providerAdaptersApi: adapters }))
const refreshAll = vi.hoisted(() => vi.fn())
vi.mock('@/stores/admin', () => ({
  useAdminStore: () => ({ providers: [], refreshAll }),
}))

const fixture = {
  id: 3,
  key: 'llm_primary',
  name: 'OpenAI Primary',
  type: 'llm',
  adapter: 'openai',
  config_json: JSON.stringify({
    model: 'gpt-4o-mini',
    base_url: 'https://user:secret@example.test/v1?token=private',
    api_key: 'must-not-display',
    temperature: 0.5,
  }),
  enabled: 1,
  revision: 4,
  created_at: 1,
  updated_at: 2,
  credential_env: 'OPENAI_API_KEY',
  runtime_status: 'not_loaded',
  runtime_matches_desired: false,
  requires_restart: false,
  runtime: {
    desired_revision: 4,
    desired_state: 'cold',
    ready_revisions: [],
    can_prepare: true,
    failure_code: null,
  },
}

function render(realForm = false) {
  return mount(ProviderDetailPage, {
    global: {
      stubs: {
        ProviderTestPanel: { template: '<div data-test-panel>Manual test</div>' },
        ProviderFormModal: !realForm,
        Teleport: true,
        ConfirmDialog: true,
      },
    },
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  route.params.key = 'llm_primary'
  api.get.mockResolvedValue({ ...fixture })
  api.templates.mockResolvedValue({ items: [], total: 0, page: 1, page_size: 50 })
  adapters.get.mockResolvedValue({
    adapter: 'openai',
    type: 'llm',
    config_schema: { fields: [
      { key: 'temperature', type: 'integer', label: 'Temperature' },
      { key: 'api_key', type: 'string', label: 'API key' },
    ] },
  })
  api.prepare.mockResolvedValue({})
  refreshAll.mockResolvedValue(undefined)
})

it.each([
  { type: 'tts', adapter: 'kokoro' },
  { type: 'llm', adapter: 'openai' },
])('saves edits from the real $type modal and reloads the persisted provider', async ({ type, adapter }) => {
  const current = { ...fixture, type, adapter, source: 'database', config_json: JSON.stringify({ model: 'original' }) }
  const updated = { ...current, name: 'Updated provider', config_json: JSON.stringify({ model: 'updated' }), revision: 5 }
  api.get.mockResolvedValueOnce(current).mockResolvedValue(updated)
  api.update.mockResolvedValue(updated)
  const wrapper = render(true)
  await flushPromises()
  const edit = wrapper.findAll('button').find((button) => button.text() === 'Edit')!
  await edit.trigger('click')
  await flushPromises()
  const modal = wrapper.getComponent(ProviderFormModal)
  await modal.get('input[required]').setValue('Updated provider')
  modal.getComponent(ProviderConfigEditor).vm.$emit('update:modelValue', { model: 'updated' })
  await modal.get('form').trigger('submit')
  await flushPromises()
  expect(api.update).toHaveBeenCalledExactlyOnceWith('llm_primary', {
    name: 'Updated provider', adapter, config_json: { model: 'updated' }, enabled: true,
  }, 4)
  expect(api.get).toHaveBeenCalledTimes(2)
  expect(refreshAll).toHaveBeenCalledOnce()
  expect(wrapper.text()).toContain('Updated provider')
  wrapper.unmount()
})
afterEach(() => {
  vi.clearAllMocks()
})

it.each(['gateway', 'database', undefined])('shows the Gateway tag on detail only for Gateway models (source=%s)', async (source) => {
  api.get.mockResolvedValue({ ...fixture, source })
  const wrapper = render()
  await flushPromises()
  expect(wrapper.findComponent(Badge).exists()).toBe(source === 'gateway')
  if (source === 'gateway') expect(wrapper.getComponent(Badge).text()).toBe('Gateway')
  wrapper.unmount()
})

it('loads a direct link without running tests or preparing runtime, and redacts secrets', async () => {
  const wrapper = render()
  await flushPromises()
  expect(api.get).toHaveBeenCalledWith('llm_primary', expect.any(AbortSignal))
  expect(api.templates).toHaveBeenCalledWith('llm_primary', 1, 50, expect.any(AbortSignal))
  expect(api.testLlm).not.toHaveBeenCalled()
  expect(api.prepare).not.toHaveBeenCalled()
  expect(wrapper.text()).toContain('OpenAI Primary')
  expect(wrapper.text()).toContain('cold')
  expect(wrapper.text()).toContain('gpt-4o-mini')
  expect(wrapper.text()).toContain('https://***@example.test/v1?token=***')
  expect(wrapper.text()).not.toContain('must-not-display')
  expect(wrapper.text()).not.toContain('private')
  expect(wrapper.text()).not.toContain('Last test result')
  wrapper.unmount()
})

it('fetches the new provider when the key changes and does not carry a test result between pages', async () => {
  const wrapper = render()
  await flushPromises()
  route.params.key = 'llm_secondary'
  api.get.mockResolvedValueOnce({ ...fixture, key: 'llm_secondary', name: 'Secondary LLM' })
  await flushPromises()
  expect(api.get).toHaveBeenLastCalledWith('llm_secondary', expect.any(AbortSignal))
  expect(wrapper.text()).toContain('Secondary LLM')
  expect(wrapper.text()).not.toContain('OpenAI Primary')
  wrapper.unmount()
})

it('enables Prepare only on explicit click and prevents deletion while bound', async () => {
  api.templates.mockResolvedValue({ items: [{ key: 'default', name: 'Default', provider_type: 'llm', enabled: true }], total: 1 })
  const wrapper = render()
  await flushPromises()
  const prepareButton = wrapper.findAll('button').find((button) => button.text().includes('Prepare runtime'))
  expect(prepareButton).toBeDefined()
  await prepareButton!.trigger('click')
  await flushPromises()
  expect(api.prepare).toHaveBeenCalledWith('llm_primary')
  expect(api.remove).not.toHaveBeenCalled()
  expect(wrapper.text()).toContain('Default')
  wrapper.unmount()
})

it.each(['cold', 'ready'])('config mutations stay disabled when runtime is %s', async (state) => {
  api.get.mockResolvedValue({ ...fixture, key: 'gateway:cx/gpt-6-luna', source: 'gateway', config_json: '{}', runtime: { ...fixture.runtime, desired_state: state } })
  const wrapper = render()
  await flushPromises()
  const mutations = wrapper.findAll('button').filter((button) => /Edit|Disable|Delete/.test(button.text()))
  expect(mutations).toHaveLength(4)
  for (const button of mutations) expect(button.attributes('disabled')).toBeDefined()
  expect(wrapper.find('[data-test-panel]').exists()).toBe(true)
  expect(api.update).not.toHaveBeenCalled()
  expect(api.remove).not.toHaveBeenCalled()
})

it('displays multi_select capability tags in configuration details when present', async () => {
  api.get.mockResolvedValue({
    ...fixture,
    config_json: JSON.stringify({
      model: 'gpt-4o',
      tags: ['chat', 'vision', 'image'],
    }),
  })
  adapters.get.mockResolvedValue({
    adapter: 'openai',
    type: 'llm',
    config_schema: {
      fields: [
        { key: 'tags', type: 'multi_select', label: 'Capability tags', enum_values: ['chat', 'vision', 'image', 'video'] },
      ],
    },
  })
  const wrapper = render()
  await flushPromises()
  expect(wrapper.text()).toContain('Capability tags')
  expect(wrapper.text()).toContain('chat, vision, image')
  wrapper.unmount()
})

it('switches between the LLM detail tabs including Usage', async () => {
  const wrapper = render()
  await flushPromises()
  const navButtons = wrapper.findAll('nav[aria-label="Provider detail sections"] button')
  expect(navButtons).toHaveLength(6)

  for (const button of navButtons) {
    await button.trigger('click')
    await flushPromises()
    expect(button.classes()).toContain('border-primary/40')
  }
  wrapper.unmount()
})


it('renders Usage KPIs for LLM providers and hides the tab for non-LLM providers', async () => {
  const wrapper = render()
  await flushPromises()
  const usageTab = wrapper.get('[data-usage-tab]')
  await usageTab.trigger('click')
  await flushPromises()
  expect(usageApi.providerUsage).toHaveBeenCalledWith('llm_primary', '24h', 'hour', expect.any(AbortSignal))
  expect(wrapper.get('[data-provider-usage]').text()).toContain('123')
  expect(wrapper.get('[data-provider-usage]').text()).toContain('45')
  expect(wrapper.get('[data-provider-usage]').text()).toContain('50%')
  wrapper.unmount()

  api.get.mockResolvedValue({ ...fixture, type: 'tts' })
  const nonLlm = render()
  await flushPromises()
  expect(nonLlm.find('[data-usage-tab]').exists()).toBe(false)
  expect(nonLlm.find('[data-provider-usage]').exists()).toBe(false)
  nonLlm.unmount()
})

it('shows a gateway model with its tags and a link to its editor', async () => {
  api.get.mockResolvedValue({
    ...fixture,
    key: 'gateway:cx/gpt-6-luna',
    source: 'gateway',
    adapter: 'gateway',
    config_json: JSON.stringify({ model: 'gpt-6-luna', tags: ['chat', 'vision'] }),
  })
  const wrapper = render()
  await flushPromises()
  expect(adapters.get).not.toHaveBeenCalled()
  const link = wrapper.get('[data-gateway-model-edit]')
  expect(JSON.parse(link.attributes('data-to')!)).toEqual({
    name: 'llm-gateway-model',
    params: { modelId: '7' },
  })
  expect(wrapper.text()).toContain('gpt-6-luna')
  expect(wrapper.text()).toContain('chat, vision')
})
