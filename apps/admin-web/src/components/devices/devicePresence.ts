import type { Locale } from '@/composables/useI18n'
import { translate } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'
import { formatRelativeTime } from '@/lib/formatRelativeTime'

export type DevicePresenceState = 'in_session' | 'reachable' | 'offline' | 'unknown'
export type DevicePresenceTone = 'success' | 'info' | 'warning' | 'muted'

export interface DevicePresencePresentation {
  state: DevicePresenceState
  label: string
  tone: DevicePresenceTone
  lastSeen: string
}

export interface DevicePresencePayload {
  state: string
  last_seen_at: number | null
}

const labels: Record<DevicePresenceState, MessageKey> = {
  in_session: 'devicePresence.inSession',
  reachable: 'devicePresence.reachable',
  offline: 'devicePresence.offline',
  unknown: 'devicePresence.unknown',
}

const tones: Record<DevicePresenceState, DevicePresenceTone> = {
  in_session: 'success',
  reachable: 'info',
  offline: 'warning',
  unknown: 'muted',
}

function knownState(value: unknown): DevicePresenceState {
  switch (value) {
    case 'in_session':
    case 'reachable':
    case 'offline':
      return value
    default:
      return 'unknown'
  }
}

function lastSeenLabel(lastSeenAt: number | null | undefined, locale: Locale, now: number): string {
  if (typeof lastSeenAt !== 'number' || !Number.isFinite(lastSeenAt)) return translate('devicePresence.notSeen')

  const timestamp = new Date(lastSeenAt)
  return Number.isNaN(timestamp.getTime())
    ? translate('devicePresence.notSeen')
    : formatRelativeTime(timestamp.toISOString(), locale, now)
}

/** Maps API states to one shared card/detail presentation, with a safe fallback for unknown values. */
export function presentDevicePresence(
  presence: DevicePresencePayload | undefined,
  locale: Locale,
  now = Date.now(),
): DevicePresencePresentation {
  const normalizedState = knownState(presence?.state)
  return {
    state: normalizedState,
    label: translate(labels[normalizedState]),
    tone: tones[normalizedState],
    lastSeen: lastSeenLabel(presence?.last_seen_at, locale, now),
  }
}
