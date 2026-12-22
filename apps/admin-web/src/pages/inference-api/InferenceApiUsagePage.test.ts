import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'

import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiKey, InferenceApiUsage, InferenceApiUsageCounts } from '@/api/types/inference-api'
import { setLocale } from '@/composables/useI18n'

import InferenceApiUsagePage from './InferenceApiUsagePage.vue'

const counts = (overrides: Partial<InferenceApiUsageCounts> = {}): InferenceApiUsageCounts => ({
  requests: 0,
  failures: 0,
  unknown_usage: 0,
  input_tokens: 0,
  output_tokens: 0,
  cached_input_tokens: 0,
  reasoning_tokens: 0,
  input_characters: 0,
  ...overrides,
})

const activeKey: InferenceApiKey = {
  id: 'key_1', name: 'Cursor', key_prefix: 'vela-sk-AbCd', enabled: true, revision: 1,
  created_at: 1793000000, updated_at: 1793000000, last_used_at: null, revoked_at: null,
}
const oldKey: InferenceApiKey = { ...activeKey, id: 'key_2', name: 'Old CI', revoked_at: 1793100000 }

const usageWithTraffic: InferenceApiUsage = {
  range: '24h',
  bucket: 'hour',
  totals: counts({ requests: 100, failures: 25, input_tokens: 12400, output_tokens: 3000, cached_input_tokens: 500, reasoning_tokens: 40 }),
  series: [{ period_start: 1793000000, counts: counts({ requests: 100, failures: 25, input_tokens: 12400, output_tokens: 3000 }) }],
  by_key: [{ key_id: 'key_1', name: 'Cursor', revoked: false, counts: counts({ requests: 100, input_tokens: 12400, output_tokens: 3000 }) }],
  by_model: [{ model_id: 'openai_codex/gpt-5.3-codex', counts: counts({ requests: 100, input_tokens: 12400, output_tokens: 3000 }) }],
}

const emptyUsage: InferenceApiUsage = {
  range: '24h', bucket: 'hour', totals: counts(), series: [], by_key: [], by_model: [],
}

function makeRouter() {
  const stub = { template: '<div />' }
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/inference-api', name: 'inference-api', component: stub },
      { path: '/inference-api/usage', name: 'inference-api-usage', component: InferenceApiUsagePage },
      { path: '/inference-api/reference', name: 'inference-api-reference', component: stub },
      { path: '/inference-api/keys', name: 'inference-api-keys', component: stub },
    ],
  })
}

async function mountPage(path = '/inference-api/usage') {
  const router = makeRouter()
  await router.push(path)
  await router.isReady()
  const wrapper = mount(InferenceApiUsagePage, { global: { plugins: [router], stubs: { Teleport: true } } })
  await flushPromises()
  return { wrapper, router }
}

function mockLoaded(usage: InferenceApiUsage = usageWithTraffic) {
  vi.spyOn(inferenceApi, 'listKeys').mockResolvedValue({ keys: [activeKey, oldKey] })
  return vi.spyOn(inferenceApi, 'usage').mockResolvedValue({ usage })
}

describe('Inference API usage page', () => {
  beforeEach(() => {
    setLocale('en')
    vi.restoreAllMocks()
  })

  it('loads 24h hourly usage by default and shows KPI values in compact form', async () => {
    const usage = mockLoaded()
    const { wrapper } = await mountPage()

    expect(usage).toHaveBeenCalledWith({ range: '24h', bucket: 'hour', keyId: undefined }, expect.any(AbortSignal))
    expect(wrapper.get('[data-usage-kpi="input"]').text()).toContain('12.4K')
    expect(wrapper.get('[data-usage-kpi="input"]').attributes('title')).toContain('12,400')
  })

  it('reads range and key from the URL and writes them back when changed', async () => {
    const usage = mockLoaded()
    const { wrapper, router } = await mountPage('/inference-api/usage?range=7d&key_id=key_1')

    expect(usage).toHaveBeenCalledWith({ range: '7d', bucket: 'day', keyId: 'key_1' }, expect.any(AbortSignal))

    const thirty = wrapper.findAll('button').find((button) => button.text() === '30 days')!
    await thirty.trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query).toMatchObject({ range: '30d', key_id: 'key_1' })
    expect(usage).toHaveBeenLastCalledWith({ range: '30d', bucket: 'day', keyId: 'key_1' }, expect.any(AbortSignal))
  })

  it('sets the key filter when a row in the by-key table is clicked', async () => {
    const usage = mockLoaded()
    const { wrapper, router } = await mountPage()

    await wrapper.get('[data-usage-key-row="key_1"]').trigger('click')
    await flushPromises()

    expect(router.currentRoute.value.query.key_id).toBe('key_1')
    expect(usage).toHaveBeenLastCalledWith({ range: '24h', bucket: 'hour', keyId: 'key_1' }, expect.any(AbortSignal))
  })

  it('suffixes revoked keys in the key filter', async () => {
    mockLoaded()
    const { wrapper } = await mountPage()

    const options = wrapper.findAll('select option').map((option) => option.text())
    expect(options).toEqual(['All', 'Cursor', 'Old CI (revoked)'])
  })

  it('colours the error rate by threshold and notes unknown usage', async () => {
    mockLoaded()
    const { wrapper } = await mountPage()
    expect(wrapper.get('[data-usage-kpi="errors"] .text-2xl').classes()).toContain('text-danger')
    expect(wrapper.text()).not.toContain('requests without token usage')

    mockLoaded({ ...usageWithTraffic, totals: counts({ requests: 100, failures: 8, unknown_usage: 2 }) })
    const next = await mountPage()
    expect(next.wrapper.get('[data-usage-kpi="errors"] .text-2xl').classes()).toContain('text-amber-600')
    expect(next.wrapper.text()).toContain('2 requests without token usage')
  })

  it('shows synthesized characters only when speech was used', async () => {
    mockLoaded()
    const { wrapper } = await mountPage()
    expect(wrapper.get('[data-usage-kpi="input"]').text()).not.toContain('Speech')

    mockLoaded({ ...usageWithTraffic, totals: counts({ requests: 1, input_characters: 1500 }) })
    const next = await mountPage()
    expect(next.wrapper.get('[data-usage-kpi="input"]').text()).toContain('Speech: 1.5K characters')
  })

  it('shows the empty state with KPIs at zero and a link back to the overview', async () => {
    mockLoaded(emptyUsage)
    const { wrapper } = await mountPage()

    expect(wrapper.get('[data-usage-empty]').text()).toContain('No calls in this period yet')
    expect(wrapper.get('[data-usage-kpi="requests"]').text()).toContain('0')
    expect(wrapper.find('[data-usage-chart-panel]').exists()).toBe(false)
  })

  it('keeps previous data visible while a new filter loads and aborts the stale request', async () => {
    const usage = mockLoaded()
    const { wrapper } = await mountPage()

    let resolveNext!: (value: { usage: InferenceApiUsage }) => void
    usage.mockImplementation(() => new Promise((resolve) => { resolveNext = resolve }))
    const first = usage.mock.calls[0][1] as AbortSignal

    await wrapper.get('[data-usage-key-row="key_1"]').trigger('click')
    await flushPromises()

    expect(first.aborted).toBe(true)
    expect(wrapper.get('[data-usage-page-body]').attributes('aria-busy')).toBe('true')
    expect(wrapper.get('[data-usage-kpi="input"]').text()).toContain('12.4K')

    resolveNext({ usage: emptyUsage })
    await flushPromises()
    expect(wrapper.get('[data-usage-page-body]').attributes('aria-busy')).toBe('false')
  })
})
