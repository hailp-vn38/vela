import { jsonRequest, requestJson } from '@/api/client'
import type { SyncConfiguration, SyncDeployKey, SyncSettingsInput, SyncStatus } from '@vela/knowledge-ui'

export type KnowledgeSyncView = {
  status: SyncStatus
  configuration: SyncConfiguration
  deploy_key: SyncDeployKey | null
}

const SYNC = '/api/admin/knowledge/sync'

/** Vault sync settings edited on the Wiki settings page. */
export const knowledgeSyncApi = {
  view: () => requestJson<KnowledgeSyncView>(SYNC),
  async configure(input: SyncSettingsInput): Promise<SyncStatus> {
    return (await requestJson<{ status: SyncStatus }>(SYNC, jsonRequest('PUT', input))).status
  },
  async disable() { await requestJson(SYNC, { method: 'DELETE' }) },
  async deployKey() { return (await knowledgeSyncApi.view()).deploy_key },
  createDeployKey: (rotate: boolean) =>
    requestJson<SyncDeployKey>(`${SYNC}/deploy-key`, jsonRequest('POST', { rotate })),
  testRemote: (remote_url: string, branch: string) =>
    requestJson<{ branch_exists: boolean }>(`${SYNC}/test`, jsonRequest('POST', { remote_url, branch })),
}
