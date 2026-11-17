import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'

import type { HealthEntry, HealthStatus } from '@/api/types/providers'
import ProviderHealthBadge from './ProviderHealthBadge.vue'

const labels: Record<HealthStatus, string> = {
  up: 'Up',
  degraded: 'Degraded',
  down: 'Down',
  unknown: 'Unknown',
}

it.each(Object.entries(labels) as [HealthStatus, string][])(
  'shows the %s state with a matching label and color hook',
  (status, label) => {
    const health: HealthEntry = {
      provider: { origin: 'database', kind: 'llm', key: 'provider_primary' },
      status,
      reason: status === 'up' ? 'ok' : 'probe_unsupported',
      checked_at: Date.parse('2026-11-17T10:00:00Z'),
      latency_ms: 42,
      consecutive_failures: status === 'down' ? 2 : 0,
      source: 'probe',
      detail: null,
    }
    const wrapper = mount(ProviderHealthBadge, { props: { health } })
    expect(wrapper.get('[data-provider-health-badge]').attributes('data-health-status')).toBe(status)
    expect(wrapper.text()).toBe(label)
    expect(wrapper.get('[data-provider-health-badge]').attributes('title')).toContain('42 ms')
  },
)

it('shows unknown when no health entry has been observed', () => {
  const wrapper = mount(ProviderHealthBadge, { props: { health: null } })
  expect(wrapper.get('[data-provider-health-badge]').attributes('data-health-status')).toBe('unknown')
  expect(wrapper.text()).toBe('Unknown')
})
