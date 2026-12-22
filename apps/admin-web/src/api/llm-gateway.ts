import { jsonRequest, requestJson, withQuery } from './client'
import type {
  GatewayAccountQuota,
  GatewayAccountView,
  GatewayModelInput,
  GatewayModelView,
  GatewayPoolDetailView,
  GatewayUpstreamModel,
  GatewayVendor,
  GatewayVendorInfo,
  OAuthCallbackSubmission,
  OAuthLoginChallenge,
  OAuthPollStatus,
  StartOAuthLoginInput,
  UpdateGatewayAccountInput,
} from './types/llm-gateway'

const basePath = '/api/admin/llm-gateway'

function accountPath(accountKey: string): string {
  return `${basePath}/accounts/${encodeURIComponent(accountKey)}`
}

function poolPath(vendor: GatewayVendor): string {
  return `${basePath}/pools/${encodeURIComponent(vendor)}`
}

function modelPath(id: number): string {
  return `${basePath}/models/${id}`
}

function sessionPath(sessionId: string): string {
  return `${basePath}/oauth/sessions/${encodeURIComponent(sessionId)}`
}

export const llmGatewayApi = {
  listVendors(signal?: AbortSignal) {
    return requestJson<{ vendors: GatewayVendorInfo[] }>(`${basePath}/vendors`, {}, { signal })
  },
  getPoolDetail(vendor: GatewayVendor, signal?: AbortSignal) {
    return requestJson<{ pool: GatewayPoolDetailView }>(poolPath(vendor), {}, { signal })
  },
  /** The models the vendor itself lists, not the ones added to the gateway. */
  listUpstreamModels(vendor: GatewayVendor, signal?: AbortSignal) {
    return requestJson<{ models: GatewayUpstreamModel[] }>(
      `${poolPath(vendor)}/upstream-models`,
      {},
      { signal },
    )
  },
  listModels(signal?: AbortSignal) {
    return requestJson<{ models: GatewayModelView[] }>(`${basePath}/models`, {}, { signal })
  },
  createModel(input: GatewayModelInput, signal?: AbortSignal) {
    return requestJson<{ model: GatewayModelView }>(
      `${basePath}/models`,
      jsonRequest('POST', input),
      { signal },
    )
  },
  replaceModel(id: number, input: GatewayModelInput, signal?: AbortSignal) {
    return requestJson<{ model: GatewayModelView }>(
      modelPath(id),
      jsonRequest('PUT', input),
      { signal },
    )
  },
  deleteModel(id: number, signal?: AbortSignal) {
    return requestJson<{ deleted: boolean }>(modelPath(id), { method: 'DELETE' }, { signal })
  },
  listAccounts(vendor?: GatewayVendor, signal?: AbortSignal) {
    return requestJson<{ accounts: GatewayAccountView[] }>(
      withQuery(`${basePath}/accounts`, { vendor }),
      {},
      { signal },
    )
  },
  listQuotas(params?: { vendor?: GatewayVendor; force?: boolean }, signal?: AbortSignal) {
    return requestJson<{ quotas: GatewayAccountQuota[] }>(
      withQuery(`${basePath}/quotas`, {
        vendor: params?.vendor,
        force: params?.force ? 'true' : undefined,
      }),
      {},
      { signal },
    )
  },
  getAccountQuota(accountKey: string, force = false, signal?: AbortSignal) {
    return requestJson<{ quota: GatewayAccountQuota }>(
      withQuery(`${accountPath(accountKey)}/quota`, {
        force: force ? 'true' : undefined,
      }),
      force ? jsonRequest('POST', {}) : {},
      { signal },
    )
  },
  startOAuth(input: StartOAuthLoginInput, signal?: AbortSignal) {
    return requestJson<OAuthLoginChallenge>(
      `${basePath}/oauth/start`,
      jsonRequest('POST', input),
      { signal },
    )
  },
  completeOAuthSession(sessionId: string, submission: OAuthCallbackSubmission, signal?: AbortSignal) {
    return requestJson<{ account: GatewayAccountView }>(
      `${sessionPath(sessionId)}/complete`,
      jsonRequest('POST', submission),
      { signal },
    )
  },
  pollOAuthSession(sessionId: string, signal?: AbortSignal) {
    return requestJson<OAuthPollStatus>(
      `${sessionPath(sessionId)}/poll`,
      jsonRequest('POST', {}),
      { signal },
    )
  },
  refreshAccount(accountKey: string, signal?: AbortSignal) {
    return requestJson<{ account: GatewayAccountView }>(
      `${accountPath(accountKey)}/refresh`,
      jsonRequest('POST', {}),
      { signal },
    )
  },
  clearCooldown(accountKey: string, signal?: AbortSignal) {
    return requestJson<{ account: GatewayAccountView }>(
      `${accountPath(accountKey)}/clear-cooldown`,
      jsonRequest('POST', {}),
      { signal },
    )
  },
  updateAccount(accountKey: string, input: UpdateGatewayAccountInput, signal?: AbortSignal) {
    return requestJson<{ account: GatewayAccountView }>(
      accountPath(accountKey),
      jsonRequest('PATCH', input),
      { signal },
    )
  },
  deleteAccount(accountKey: string, signal?: AbortSignal) {
    return requestJson<{ deleted: boolean }>(
      accountPath(accountKey),
      { method: 'DELETE' },
      { signal },
    )
  },
}
