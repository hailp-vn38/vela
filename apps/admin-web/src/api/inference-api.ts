import { jsonRequest, requestJson, withQuery } from './client'
import type {
  CreatedInferenceApiKey,
  InferenceApiKey,
  InferenceApiModel,
  InferenceApiStatus,
  InferenceApiUsage,
  InferenceApiUsageCounts,
} from './types/inference-api'
import type { LlmUsageBucket, LlmUsageRange } from './llm-usage'

const basePath = '/api/admin/inference-api'

function keyPath(id: string): string {
  return `${basePath}/keys/${encodeURIComponent(id)}`
}

function aliasPath(providerKey: string): string {
  return `${basePath}/models/${encodeURIComponent(providerKey)}/alias`
}

export const inferenceApi = {
  status(signal?: AbortSignal) {
    return requestJson<{ status: InferenceApiStatus }>(`${basePath}/status`, {}, { signal })
  },
  listKeys(params?: { includeRevoked?: boolean }, signal?: AbortSignal) {
    return requestJson<{ keys: InferenceApiKey[] }>(
      withQuery(`${basePath}/keys`, { include_revoked: params?.includeRevoked ? 'true' : undefined }),
      {},
      { signal },
    )
  },
  createKey(input: { name: string }, signal?: AbortSignal) {
    return requestJson<CreatedInferenceApiKey>(`${basePath}/keys`, jsonRequest('POST', input), { signal })
  },
  updateKey(id: string, input: { name?: string; enabled?: boolean }, revision: number, signal?: AbortSignal) {
    return requestJson<{ key: InferenceApiKey }>(keyPath(id), jsonRequest('PATCH', input), { revision, signal })
  },
  revokeKey(id: string, signal?: AbortSignal) {
    return requestJson<void>(keyPath(id), { method: 'DELETE' }, { signal })
  },
  listModels(signal?: AbortSignal) {
    return requestJson<{ models: InferenceApiModel[] }>(`${basePath}/models`, {}, { signal })
  },
  setAlias(providerKey: string, alias: string, signal?: AbortSignal) {
    return requestJson<{ model: InferenceApiModel }>(
      aliasPath(providerKey),
      jsonRequest('PUT', { alias }),
      { signal },
    )
  },
  deleteAlias(providerKey: string, signal?: AbortSignal) {
    return requestJson<void>(aliasPath(providerKey), { method: 'DELETE' }, { signal })
  },
  async usage(
    params: { range: LlmUsageRange; bucket: LlmUsageBucket; keyId?: string },
    signal?: AbortSignal,
  ) {
    const response = await requestJson<{ usage: WireUsage }>(
      withQuery(`${basePath}/usage`, {
        range: params.range,
        bucket: params.bucket,
        key_id: params.keyId,
      }),
      {},
      { signal },
    )
    return { usage: fromWireUsage(response.usage) }
  },
}

/** The server sends counts flat on each row (spec ticket 08); the page reads them nested. */
type WireCounts = InferenceApiUsageCounts
interface WireUsage {
  range: InferenceApiUsage['range']
  bucket: InferenceApiUsage['bucket']
  totals: WireCounts
  series: (WireCounts & { bucket_start: number })[]
  by_key: (WireCounts & { api_key_id: number | string; name: string; revoked: boolean })[]
  by_model: (WireCounts & { model_id: string })[]
}

function countsOf(row: WireCounts): InferenceApiUsageCounts {
  return {
    requests: row.requests,
    failures: row.failures,
    unknown_usage: row.unknown_usage,
    input_tokens: row.input_tokens,
    output_tokens: row.output_tokens,
    cached_input_tokens: row.cached_input_tokens,
    reasoning_tokens: row.reasoning_tokens,
  }
}

function fromWireUsage(usage: WireUsage): InferenceApiUsage {
  return {
    range: usage.range,
    bucket: usage.bucket,
    totals: countsOf(usage.totals),
    series: usage.series.map((row) => ({ period_start: row.bucket_start, counts: countsOf(row) })),
    by_key: usage.by_key.map((row) => ({
      key_id: String(row.api_key_id),
      name: row.name,
      revoked: row.revoked,
      counts: countsOf(row),
    })),
    by_model: usage.by_model.map((row) => ({ model_id: row.model_id, counts: countsOf(row) })),
  }
}
