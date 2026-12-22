import type { GatewayVendor } from './llm-gateway'
import type { LlmUsageBucket, LlmUsageRange } from '../llm-usage'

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
  id: number
  model_id: string
  alias: string | null
  vendor: GatewayVendor
  model: string
  display_name: string
  enabled: boolean
  tags: string[]
}

export interface InferenceApiUsageCounts {
  requests: number
  failures: number
  unknown_usage: number
  input_tokens: number
  output_tokens: number
  cached_input_tokens: number
  reasoning_tokens: number
  /** Characters synthesized by `/v1/audio/speech`, which has no token counts. */
  input_characters: number
}

export interface InferenceApiUsageSeriesPoint {
  period_start: number
  counts: InferenceApiUsageCounts
}

export interface InferenceApiUsageByKey {
  key_id: string
  name: string
  revoked: boolean
  counts: InferenceApiUsageCounts
}

export interface InferenceApiUsageByModel {
  model_id: string
  counts: InferenceApiUsageCounts
}

export interface InferenceApiUsage {
  range: LlmUsageRange
  bucket: LlmUsageBucket
  totals: InferenceApiUsageCounts
  series: InferenceApiUsageSeriesPoint[]
  by_key: InferenceApiUsageByKey[]
  by_model: InferenceApiUsageByModel[]
}
