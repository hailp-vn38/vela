import type { SystemResources } from '@/api/types/system'
import type { MessageKey } from '@/i18n/messages'

type Reading = number | null | undefined

function valid(value: Reading): value is number {
  return value != null && Number.isFinite(value) && value >= 0
}

export function formatBytes(value: Reading): string {
  if (!valid(value)) return '—'
  return value >= 1024 ** 3 ? `${(value / 1024 ** 3).toFixed(1)} GiB` : `${(value / 1024 ** 2).toFixed(1)} MiB`
}

export function formatPercent(value: Reading): string {
  return valid(value) ? `${value.toFixed(1)}%` : '—'
}

export function percentageOf(used: Reading, total: Reading): number | null {
  return valid(used) && valid(total) && total > 0 ? Math.min(100, (used / total) * 100) : null
}

export function diskUsedBytes(storage: SystemResources['storage'] | undefined): number | null {
  return valid(storage?.total_bytes) && valid(storage?.available_bytes)
    ? Math.max(0, storage.total_bytes - storage.available_bytes)
    : null
}

/** The two largest units, such as "3d 4h". */
export function formatUptime(seconds: Reading, t: (key: MessageKey) => string): string {
  if (!valid(seconds)) return '—'
  const units: [number, MessageKey][] = [
    [86400, 'system.deck.day'], [3600, 'system.deck.hour'], [60, 'system.deck.minute'], [1, 'system.deck.second'],
  ]
  let remaining = Math.floor(seconds)
  const parts: string[] = []
  for (const [size, key] of units) {
    const value = Math.floor(remaining / size)
    remaining %= size
    if (value > 0 || (size === 1 && parts.length === 0)) parts.push(`${value}${t(key)}`)
    if (parts.length === 2) break
  }
  return parts.join(' ')
}
