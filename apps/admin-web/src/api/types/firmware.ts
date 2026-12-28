export type FirmwareArtifactKind = 'ota' | 'full' | 'app' | 'music'

export interface FirmwareArtifact {
  kind: FirmwareArtifactKind
  size: number
  sha256: string
}

export interface FirmwareRelease {
  id: string
  board_type: string
  board_name: string
  version: string
  build_id: string
  /** The ESP32 chip the image was built for; absent for the panel. */
  chip_id?: number
  source_revision: string | null
  created_at: number
  artifacts: FirmwareArtifact[]
  devices_running: number
  devices_pending: number
}

export type FirmwareUpdateState = 'waiting' | 'downloading' | 'installing' | 'done' | 'failed'

/** What a Device reported, and the release chosen for it. */
export interface DeviceFirmware {
  device_id: string
  name: string | null
  version: string | null
  build_id: string | null
  board_type: string | null
  board_name: string | null
  updatable: number
  /** How often the Device asks by itself; null when it only asks at startup. */
  poll_seconds: number | null
  reported_at: number | null
  release_id: string | null
  state: FirmwareUpdateState | null
  attempts: number
  error: string | null
  updated_at: number | null
}
