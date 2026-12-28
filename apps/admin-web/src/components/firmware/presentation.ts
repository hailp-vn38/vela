import type { DeviceFirmware, FirmwareRelease } from '@/api/types/firmware'
import type { MessageKey } from '@/i18n/messages'

export function isUpdating(device: DeviceFirmware) {
  return device.state === 'waiting' || device.state === 'downloading' || device.state === 'installing'
}

export function matchesBoard(device: DeviceFirmware, release: FirmwareRelease) {
  return device.board_type === release.board_type && device.board_name === release.board_name
}

export function updateStatus(device: DeviceFirmware): { key: MessageKey; params?: { count: number } } | undefined {
  switch (device.state) {
    case 'waiting':
      if (device.attempts > 0) return { key: 'firmware.state.retrying', params: { count: device.attempts + 1 } }
      return { key: device.poll_seconds === null ? 'firmware.state.waitingRestart' : 'firmware.state.waitingIdle' }
    case null: return undefined
    default: return { key: `firmware.state.${device.state}` }
  }
}

const errors = ['install_failed', 'download_failed', 'board_mismatch', 'not_updatable', 'image_too_large', 'release_missing'] as const

export function updateErrorKey(device: DeviceFirmware): MessageKey | undefined {
  const known = errors.find(error => error === device.error)
  return known && `firmware.error.${known}`
}

export function shortBuild(buildId: string) {
  return buildId.slice(0, 12)
}
