import { describe, expect, it } from 'vitest'
import type { AdminDevice } from '@/api/types/devices'
import { asDevice, displayDeviceDate } from './presentation'

const input: AdminDevice = {
  id: 17,
  device_id: '67:28:43:1D:95:90',
  name: 'Voice unit',
  description: null,
  agent_key: 'home',
  template_key: null,
  enabled: 1,
  metadata_json: null,
  memory_mode: 'off',
  revision: 3,
  created_at: 1_760_000_000,
  updated_at: 1_760_000_100,
  presence: { state: 'reachable', last_seen_at: 1_760_000_050_123 },
}

describe('Device presentation', () => {
  it('keeps the immutable hardware ID separate from the DB row ID', () => {
    const result = asDevice(input)
    expect(result.id).toBe('17')
    expect(result.deviceId).toBe(input.device_id)
    expect(result.agentId).toBe('home')
    expect(result.templateId).toBeUndefined()
  })

  it('maps enabled state as admission and retains presence timestamps in milliseconds', () => {
    expect(asDevice(input).admission).toBe('enabled')
    expect(asDevice(input).lastSeen).toBe(1_760_000_050_123)
    expect(asDevice(input).presence).toEqual(input.presence)
    const blocked = asDevice({ ...input, enabled: 0, template_key: 'override' })
    expect(blocked.admission).toBe('blocked')
    expect(blocked.templateId).toBe('override')
  })

  it('handles servers that do not include a presence block', () => {
    const device = asDevice({ ...input, presence: undefined })
    expect(device.presence).toBeUndefined()
    expect(device.lastSeen).toBeNull()
  })

  it('converts API seconds to a Date and handles missing timestamps', () => {
    expect(displayDeviceDate(input.created_at)?.getTime()).toBe(1_760_000_000_000)
    expect(displayDeviceDate(undefined)).toBeUndefined()
  })
})
