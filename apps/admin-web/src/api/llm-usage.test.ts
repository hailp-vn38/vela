import { expect, it, vi } from 'vitest'

const requestJson = vi.hoisted(() => vi.fn())
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client')
  return { ...actual, requestJson }
})

import { llmUsageApi } from './llm-usage'

it('requests a provider report with encoded key, selected range and bucket', async () => {
  requestJson.mockResolvedValueOnce({ totals: {}, series: [], by_model: [], by_source: [] })
  const signal = new AbortController().signal
  await llmUsageApi.providerUsage('config:llm:primary / west', '7d', 'day', signal)
  expect(requestJson).toHaveBeenCalledWith(
    '/api/admin/providers/config%3Allm%3Aprimary%20%2F%20west/usage?range=7d&bucket=day',
    {},
    { signal },
  )
})

it('requests one provider aggregate for the selected range', async () => {
  requestJson.mockResolvedValueOnce({ range: '24h', items: [] })
  await llmUsageApi.summary('24h')
  expect(requestJson).toHaveBeenCalledWith('/api/admin/llm-usage?range=24h', {}, { signal: undefined })
})
