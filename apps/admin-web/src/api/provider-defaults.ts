import { jsonRequest, request, requestJson } from './client'

export type DefaultProviderType = 'vad' | 'asr' | 'llm' | 'tts'

export interface ServerProviderDefault {
  type: DefaultProviderType
  /** The stored default as a provider reference, or null when none is stored. */
  provider_key: string | null
  /** The config file's default for this type, used while none is stored. */
  config_default: string | null
}

const defaultsPath = '/api/admin/provider-defaults'
const defaultPath = (type: DefaultProviderType) => `${defaultsPath}/${type}`

export const providerDefaultsApi = {
  async list(signal?: AbortSignal) {
    const response = await requestJson<{ items: ServerProviderDefault[] }>(defaultsPath, {}, { signal })
    return response.items
  },
  async set(type: DefaultProviderType, providerKey: string) {
    await request(defaultPath(type), jsonRequest('PUT', { provider_key: providerKey }))
  },
  async clear(type: DefaultProviderType) {
    await request(defaultPath(type), { method: 'DELETE' })
  },
}
