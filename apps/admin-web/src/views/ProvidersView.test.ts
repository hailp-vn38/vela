import { flushPromises, mount } from '@vue/test-utils'
import type { LlmUsageSummary } from '@/api/llm-usage'
import { defineComponent } from 'vue'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import { expect, it, vi } from 'vitest'

import DetailHero from '@/components/admin/DetailHero.vue'
import ProviderCatalogCard from '@/components/providers/ProviderCatalogCard.vue'
import { providerAdaptersApi } from '@/api/provider-adapters'
import ProviderCreatePage from '@/pages/providers/ProviderCreatePage.vue'
import ProviderDetailPage from '@/pages/providers/ProviderDetailPage.vue'
import ProvidersView from './ProvidersView.vue'

const providers = [
  { id: 'tts_primary', name: 'TTS Primary', type: 'tts', status: 'ready', adapter: 'test', model: '', description: '' },
  { id: 'llm_primary', name: 'LLM Primary', type: 'llm', status: 'ready', adapter: 'test', model: '', description: '', tags: ['chat', 'vision'] },
  { id: 'llm_video', name: 'LLM Video', type: 'llm', status: 'ready', adapter: 'test', model: '', description: '', tags: ['video', 'image'] },
]
const providersApiMock = vi.hoisted(() => ({
  listAll: vi.fn(async (): Promise<{ items: { key: string }[] }> => ({ items: [] })),
  get: vi.fn(async (key: string) => ({
    key, name: 'TTS Primary', type: 'tts', adapter: 'test', config_json: '{}', enabled: 1,
  })),
  templates: vi.fn(async () => ({ items: [], total: 0 })),
}))
const providerHealth = vi.hoisted(() => ({
  checkNow: vi.fn(async () => undefined),
  entries: {} as Record<string, unknown>,
}))
const usageApi = vi.hoisted(() => ({
  summary: vi.fn(async (): Promise<LlmUsageSummary> => ({
    range: '24h', since: 0, until: 1, items: [],
  })),
  providerUsage: vi.fn(),
}))
vi.mock('@/stores/admin', () => ({
  useAdminStore: () => ({
    providers, templates: [],
    searchProviders: () => providers,
    templatesUsingProvider: () => [],
    refreshAll: vi.fn(), createProvider: vi.fn(), createProviderFromSetup: vi.fn(),
  }),
}))
vi.mock('@/api/providers', () => ({
  providersApi: providersApiMock,
}))
vi.mock('@/api/llm-usage', () => ({ llmUsageApi: usageApi }))
vi.mock('@/api/provider-defaults', () => ({
  providerDefaultsApi: { list: vi.fn().mockResolvedValue([]), set: vi.fn(), clear: vi.fn() },
}))
vi.mock('@/composables/useProviderHealth', () => ({
  useProviderHealth: () => ({
    healthOf: (key: string) => providerHealth.entries[key] ?? null,
    checkNow: providerHealth.checkNow,
  }),
}))
vi.mock('@/api/provider-adapters', () => ({
  providerAdaptersApi: { list: vi.fn(async () => []), get: vi.fn(async () => ({ config_schema: { fields: [] } })) },
}))

it.each(['vad', 'asr', 'llm', 'tts'])('opens Create page with the currently viewed %s type', async (type) => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/providers', name: 'providers', component: ProvidersView },
      { path: '/providers/create', name: 'provider-create', component: ProviderCreatePage },
    ],
  })
  await router.push(`/providers?type=${type}`)
  await router.isReady()
  const wrapper = mount(defineComponent({ components: { RouterView }, template: '<RouterView />' }), {
    global: {
      plugins: [router],
      stubs: { ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true, ProviderTestPanel: true },
    },
  })
  try {
    await wrapper.get('[data-provider-create]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/providers/create')
    expect(router.currentRoute.value.query.type).toBe(type)
    expect(providerAdaptersApi.list).toHaveBeenLastCalledWith(type)
  } finally {
    wrapper.unmount()
  }
})

it.each(['header', 'browser'])('keeps the TTS tab after opening details and going back via %s', async (back) => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/providers', name: 'providers', component: ProvidersView },
      { path: '/providers/:key', name: 'provider-detail', component: ProviderDetailPage },
    ],
  })
  await router.push('/providers')
  await router.isReady()
  const wrapper = mount(defineComponent({ components: { RouterView }, template: '<RouterView />' }), {
    global: {
      plugins: [router],
      stubs: { ProviderCreateDrawer: true, ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true, ProviderTestPanel: true },
    },
  })
  try {
    const ttsTab = wrapper.findAll('[role="tab"]').find((tab) => tab.text().includes('TTS'))!
    await ttsTab.trigger('click')
    await flushPromises()
    expect(wrapper.findAllComponents(ProviderCatalogCard)).toHaveLength(1)
    wrapper.getComponent(ProviderCatalogCard).vm.$emit('open')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/providers/tts_primary')
    if (back === 'header') wrapper.getComponent(DetailHero).vm.$emit('back')
    else router.back()
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/providers')
    expect(wrapper.get('[role="tab"][aria-selected="true"]').text()).toContain('TTS')
    expect(wrapper.findAllComponents(ProviderCatalogCard).map((card) => card.props('provider').id)).toEqual(['tts_primary'])
  } finally {
    wrapper.unmount()
  }
})

it('renders capability tags on LLM cards and filters LLM providers by capability tag', async () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/providers', component: ProvidersView }],
  })
  await router.push('/providers?type=llm')
  await router.isReady()
  const wrapper = mount(ProvidersView, {
    global: {
      plugins: [router],
      stubs: { ProviderCreateDrawer: true, ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true, ProviderTestPanel: true },
    },
  })
  try {
    const cards = wrapper.findAllComponents(ProviderCatalogCard)
    expect(cards.map((card) => card.props('provider').id)).toEqual(['llm_primary', 'llm_video'])
    expect(wrapper.findAll('[data-llm-tag]').map((el) => el.text())).toEqual(['chat', 'vision', 'video', 'image'])

    const videoFilter = wrapper.get('[data-tag-filter="video"]')
    await videoFilter.trigger('click')
    await flushPromises()
    expect(wrapper.findAllComponents(ProviderCatalogCard).map((card) => card.props('provider').id)).toEqual(['llm_video'])
  } finally {
    wrapper.unmount()
  }
})

it('navigates to provider detail when clicking a compact card directly', async () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/providers', name: 'providers', component: ProvidersView },
      { path: '/providers/:key', name: 'provider-detail', component: ProviderDetailPage },
    ],
  })
  await router.push('/providers')
  await router.isReady()
  const wrapper = mount(defineComponent({ components: { RouterView }, template: '<RouterView />' }), {
    global: {
      plugins: [router],
      stubs: { ProviderCreateDrawer: true, ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true, ProviderTestPanel: true },
    },
  })
  try {
    const firstCard = wrapper.findComponent(ProviderCatalogCard)
    await firstCard.trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/providers/llm_primary')
  } finally {
    wrapper.unmount()
  }
})

it('sends the selected health filter to the server and shows the health badge', async () => {
  providersApiMock.listAll.mockResolvedValueOnce({ items: [{ key: 'llm_video' }] })
  providerHealth.entries.llm_video = {
    provider: { origin: 'database', kind: 'llm', key: 'llm_video' },
    status: 'down', reason: 'unauthorized', checked_at: null, latency_ms: null,
    consecutive_failures: 0, source: 'manual', detail: null,
  }
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/providers', component: ProvidersView }] })
  await router.push('/providers')
  await router.isReady()
  const wrapper = mount(ProvidersView, {
    global: { plugins: [router], stubs: { ProviderCreateDrawer: true, ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true } },
  })
  try {
    expect(wrapper.get('[data-provider-models]').attributes('href')).toBe('/models')
    await wrapper.get('[data-health-filter]').setValue('down')
    await flushPromises()
    expect(providersApiMock.listAll).toHaveBeenCalledWith({ health: 'down' }, expect.any(AbortSignal))
    expect(wrapper.findAllComponents(ProviderCatalogCard).map((card) => card.props('provider').id)).toEqual(['llm_video'])
    expect(wrapper.get('[data-health-status="down"]').text()).toBe('Down')
  } finally {
    wrapper.unmount()
  }
})

it('pings a provider and requests one page-wide 24-hour summary', async () => {
  usageApi.summary.mockResolvedValueOnce({
    range: '24h', since: 0, until: 1,
    items: [{ provider_key: 'llm_primary', provider_id: 1, counts: {
      requests: 3, failed_requests: 0, usage_unknown: 0, input_tokens: 120,
      output_tokens: 30, cached_input_tokens: 0, reasoning_tokens: 0,
    } }],
  })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/providers', component: ProvidersView }] })
  await router.push('/providers')
  await router.isReady()
  const wrapper = mount(ProvidersView, {
    global: { plugins: [router], stubs: { ProviderCreateDrawer: true, ProviderFormModal: true, LinkProviderTemplateDialog: true, ConfirmDialog: true } },
  })
  try {
    await flushPromises()
    expect(usageApi.summary).toHaveBeenCalledExactlyOnceWith('24h', expect.any(AbortSignal))
    const card = wrapper.findAllComponents(ProviderCatalogCard).find((item) => item.props('provider').id === 'llm_primary')!
    expect(card.text()).toContain('24h: 150 tokens · 3 req')
    await card.get('[data-provider-ping]').trigger('click')
    expect(providerHealth.checkNow).toHaveBeenCalledWith('llm_primary')
  } finally {
    wrapper.unmount()
  }
})
