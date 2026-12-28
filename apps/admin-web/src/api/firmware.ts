import { jsonRequest, request, requestBlob, requestJson } from './client'
import type { DeviceFirmware, FirmwareArtifactKind, FirmwareRelease } from './types/firmware'

const releasesPath = '/api/admin/firmware/releases'

function releasePath(id: string) {
  return `${releasesPath}/${encodeURIComponent(id)}`
}

function devicePath(deviceId: string) {
  return `/api/admin/devices/${encodeURIComponent(deviceId)}/firmware`
}

export const firmwareApi = {
  async releases(signal?: AbortSignal) {
    return (await requestJson<{ items: FirmwareRelease[] }>(releasesPath, {}, { signal })).items
  },
  async devices(signal?: AbortSignal) {
    return (await requestJson<{ items: DeviceFirmware[] }>('/api/admin/firmware/devices', {}, { signal })).items
  },
  device(deviceId: string, signal?: AbortSignal) {
    return requestJson<DeviceFirmware>(devicePath(deviceId), {}, { signal })
  },
  install(deviceId: string, releaseId: string) {
    return requestJson<DeviceFirmware>(devicePath(deviceId), jsonRequest('PUT', { release_id: releaseId }))
  },
  cancel(deviceId: string) {
    return requestJson<DeviceFirmware>(devicePath(deviceId), { method: 'DELETE' })
  },
  /** One file of an upload; `manifest.json` goes last and answers with the new release. */
  uploadFile(uploadId: string, file: File) {
    return requestJson<FirmwareRelease | undefined>(
      `/api/admin/firmware/uploads/${uploadId}/artifacts/${encodeURIComponent(file.name)}`,
      { method: 'PUT', headers: { 'Content-Type': 'application/octet-stream' }, body: file },
    )
  },
  file(releaseId: string, kind: FirmwareArtifactKind) {
    return requestBlob(`${releasePath(releaseId)}/files/${kind}`)
  },
  async remove(releaseId: string) {
    await request(releasePath(releaseId), { method: 'DELETE' })
  },
}
