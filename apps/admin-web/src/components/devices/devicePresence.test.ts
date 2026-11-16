import { beforeEach, describe, expect, it } from 'vitest'

import { setLocale } from '@/composables/useI18n'
import { presentDevicePresence } from './devicePresence'

describe('device presence presentation', () => {
  const now = Date.UTC(2026, 10, 16, 12, 0, 0)

  beforeEach(() => setLocale('en'))

  it.each([
    ['in_session', 'In session', 'success'],
    ['reachable', 'Ready', 'info'],
    ['offline', 'Disconnected', 'warning'],
    ['unknown', 'Unknown', 'muted'],
  ] as const)('presents %s with a localized label and tone', (state, label, tone) => {
    expect(presentDevicePresence({ state, last_seen_at: null }, 'en', now)).toEqual({
      state,
      label,
      tone,
      lastSeen: 'Unknown',
    })
  })

  it('uses the unknown label for an unrecognized or missing state', () => {
    expect(presentDevicePresence({ state: 'new_state', last_seen_at: null }, 'en', now).state).toBe('unknown')
    expect(presentDevicePresence(undefined, 'en', now).label).toBe('Unknown')
  })

  it('formats last_seen_at as Unix milliseconds in the selected locale', () => {
    const lastSeenAt = now - 60_000

    expect(presentDevicePresence({ state: 'reachable', last_seen_at: lastSeenAt }, 'en', now).lastSeen)
      .toBe('1 minute ago')
    setLocale('vi')
    expect(presentDevicePresence({ state: 'reachable', last_seen_at: lastSeenAt }, 'vi', now).lastSeen)
      .toBe('1 phút trước')
  })

  it('keeps null last_seen_at visible as unknown', () => {
    setLocale('vi')
    expect(presentDevicePresence({ state: 'unknown', last_seen_at: null }, 'vi', now).lastSeen)
      .toBe('Chưa rõ')
  })
})
