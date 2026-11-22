import type { GatewayVendor } from './llm-gateway'
import type { LlmUsageBucket, LlmUsageCounts, LlmUsageRange } from '../llm-usage'

export interface InferenceApiStatus {
  enabled: boolean
  base_path: string
  key_count: number
  model_count: number
}

export interface InferenceApiKey {
  id: string
  name: string
  key_prefix: string
  enabled: boolean
  revision: number
  created_at: number
  updated_at: number
  last_used_at: number | null
  revoked_at: number | null
}

export interface CreatedInferenceApiKey {
  key: InferenceApiKey
  /** Shown once in the create response; never returned again. */
  secret: string
}

export interface InferenceApiModel {
  model_id: string
  alias: string | null
  vendor: GatewayVendor
  model: string
  provider_key: string
  display_name: string
  enabled: boolean
  tags: string[]
}

export interface InferenceApiUsageSeriesPoint {
  period_start: number
  counts: LlmUsageCounts
}

export interface InferenceApiUsageByKey {
  key_id: string
  name: string
  revoked: boolean
  counts: LlmUsageCounts
}

export interface InferenceApiUsageByModel {
  model_id: string
  counts: LlmUsageCounts
}

export interface InferenceApiUsage {
  range: LlmUsageRange
  bucket: LlmUsageBucket
  totals: LlmUsageCounts
  series: InferenceApiUsageSeriesPoint[]
  by_key: InferenceApiUsageByKey[]
  by_model: InferenceApiUsageByModel[]
}
