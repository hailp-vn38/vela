import { requestJson, withQuery } from './client'

export type LlmUsageRange = '24h' | '7d' | '30d'
export type LlmUsageBucket = 'hour' | 'day'

export interface LlmUsageCounts {
  requests: number
  failed_requests: number
  usage_unknown: number
  input_tokens: number
  output_tokens: number
  cached_input_tokens: number
  reasoning_tokens: number
}

export interface LlmUsageSeriesPoint {
  period_start: number
  counts: LlmUsageCounts
}

export interface LlmUsageBreakdown {
  model: string
  counts: LlmUsageCounts
}

export interface LlmUsageSourceBreakdown {
  source: 'voice' | 'job' | 'wiki_chat' | 'memory' | 'diagnostic' | 'inference_api' | 'other'
  counts: LlmUsageCounts
}

export interface ProviderUsageReport {
  totals: LlmUsageCounts
  series: LlmUsageSeriesPoint[]
  by_model: LlmUsageBreakdown[]
  by_source: LlmUsageSourceBreakdown[]
}

export interface LlmUsageProviderTotal {
  provider_key: string
  provider_id: number | null
  counts: LlmUsageCounts
}

export interface LlmUsageSummary {
  range: LlmUsageRange
  since: number
  until: number
  items: LlmUsageProviderTotal[]
}

export const llmUsageApi = {
  providerUsage(
    key: string,
    range: LlmUsageRange,
    bucket: LlmUsageBucket,
    signal?: AbortSignal,
  ) {
    return requestJson<ProviderUsageReport>(
      withQuery(`/api/admin/providers/${encodeURIComponent(key)}/usage`, { range, bucket }),
      {},
      { signal },
    )
  },

  summary(range: LlmUsageRange, signal?: AbortSignal) {
    return requestJson<LlmUsageSummary>(
      withQuery('/api/admin/llm-usage', { range }),
      {},
      { signal },
    )
  },
}
