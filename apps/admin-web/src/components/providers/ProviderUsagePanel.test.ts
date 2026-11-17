import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'

import { llmUsageApi, type ProviderUsageReport } from '@/api/llm-usage'
import ProviderUsagePanel from './ProviderUsagePanel.vue'

const emptyReport: ProviderUsageReport = {
  totals: {
    requests: 0,
    failed_requests: 0,
    usage_unknown: 0,
    input_tokens: 0,
    output_tokens: 0,
    cached_input_tokens: 0,
    reasoning_tokens: 0,
  },
  series: [],
  by_model: [],
  by_source: [],
}

it('shows an accessible shimmer while usage is loading', async () => {
  let resolveReport!: (report: ProviderUsageReport) => void
  const request = vi.spyOn(llmUsageApi, 'providerUsage').mockImplementation(
    () => new Promise((resolve) => { resolveReport = resolve }),
  )
  const wrapper = mount(ProviderUsagePanel, { props: { providerKey: 'llm_primary' } })

  const status = wrapper.get('[role="status"][aria-busy="true"]')
  expect(status.findAll('.card-shimmer').length).toBeGreaterThan(0)
  expect(request).toHaveBeenCalledWith('llm_primary', '24h', 'hour', expect.any(AbortSignal))

  resolveReport(emptyReport)
  await flushPromises()
  expect(wrapper.find('[role="status"]').exists()).toBe(false)
  expect(wrapper.find('[data-usage-empty]').exists()).toBe(true)

  wrapper.unmount()
  request.mockRestore()
})
