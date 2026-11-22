import { jsonRequest, requestJson, withQuery } from './client'
import type {
  CreatedInferenceApiKey,
  InferenceApiKey,
  InferenceApiModel,
  InferenceApiStatus,
  InferenceApiUsage,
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
  usage(
    params: { range: LlmUsageRange; bucket: LlmUsageBucket; keyId?: string },
    signal?: AbortSignal,
  ) {
    return requestJson<{ usage: InferenceApiUsage }>(
      withQuery(`${basePath}/usage`, {
        range: params.range,
        bucket: params.bucket,
        key_id: params.keyId,
      }),
      {},
      { signal },
    )
  },
}
