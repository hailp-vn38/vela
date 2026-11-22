import type { Locale } from '@/composables/useI18n'

export interface UsageChartPoint {
  period_start: number
  counts: {
    requests: number
    failures: number
    input_tokens: number
    output_tokens: number
  }
}

export type UsageBucket = 'hour' | 'day'

export function localeTag(locale: Locale): string {
  return locale === 'vi' ? 'vi-VN' : 'en-US'
}

const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 })

/** Short form for KPI values and axis labels: 12400 -> "12.4K". */
export function compactNumber(value: number): string {
  return compact.format(value)
}

export function formatBucketTime(
  periodStart: number,
  bucket: UsageBucket,
  locale: Locale,
  style: 'axis' | 'full',
): string {
  const date = new Date(periodStart * 1000)
  const tag = localeTag(locale)
  if (style === 'full') {
    return date.toLocaleString(tag, {
      month: 'short',
      day: 'numeric',
      ...(bucket === 'hour' ? { hour: '2-digit', minute: '2-digit' } : {}),
    })
  }
  return bucket === 'hour'
    ? date.toLocaleTimeString(tag, { hour: '2-digit', minute: '2-digit' })
    : date.toLocaleDateString(tag, { month: 'short', day: 'numeric' })
}
