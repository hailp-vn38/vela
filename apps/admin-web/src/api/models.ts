import { jsonRequest, requestJson } from './client'

export type ModelPackageState = 'not_installed' | 'downloading' | 'installed' | 'failed'

export interface ModelPackageProgress {
  downloaded_bytes: number
  files_done: number
  current_file: string
  current_file_bytes: number
  current_file_expected_bytes: number | null
}

export interface ModelPackage {
  adapter: string
  type: 'vad' | 'asr' | 'tts' | 'speaker'
  display_name: string
  revision: string
  state: ModelPackageState
  disk_bytes: number | null
  progress: ModelPackageProgress | null
  error: string | null
}

export interface ModelPackageItem extends ModelPackage {
  /** Providers built on this adapter; the package cannot be removed while any exist. */
  used_by: string[]
}

const modelsPath = '/api/admin/models'
const modelPath = (adapter: string) => `${modelsPath}/${encodeURIComponent(adapter)}`

export const modelsApi = {
  async list(signal?: AbortSignal) {
    const response = await requestJson<{ items: ModelPackageItem[] }>(modelsPath, {}, { signal })
    return response.items
  },
  download(adapter: string) {
    return requestJson<ModelPackage>(`${modelPath(adapter)}/download`, jsonRequest('POST', {}))
  },
  cancel(adapter: string) {
    return requestJson<ModelPackage>(`${modelPath(adapter)}/cancel`, jsonRequest('POST', {}))
  },
  remove(adapter: string) {
    return requestJson<ModelPackage>(modelPath(adapter), { method: 'DELETE' })
  },
}
