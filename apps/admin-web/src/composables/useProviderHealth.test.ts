import { defineComponent, h, nextTick } from 'vue'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { HealthEntry, ProviderHealthSnapshot } from '@/api/types/providers'

const mocks = vi.hoisted(() => ({
  liveSnapshot: { value: null as unknown },
  health: vi.fn(),
  checkHealth: vi.fn(),
}))

vi.mock('@/composables/useSystemLive', () => ({
  useSystemLive: () => ({ snapshot: mocks.liveSnapshot }),
}))

vi.mock('@/api/providers', () => ({
  providersApi: {
    health: mocks.health,
    checkHealth: mocks.checkHealth,
  },
}))

import { useProviderHealth } from './useProviderHealth'

function entry(key: string, status: HealthEntry['status'] = 'up'): HealthEntry {
  return {
    provider: { origin: 'database', kind: 'llm', key },
    status,
    reason: status === 'up' ? 'ok' : 'unreachable',
    checked_at: 1_794_859_200_000,
    latency_ms: 14,
    consecutive_failures: status === 'down' ? 2 : 0,
    source: 'probe',
    detail: null,
  }
}

function snapshot(items: Record<string, HealthEntry>): ProviderHealthSnapshot {
  return { entries: items, generated_at: 1_794_859_200_000 }
}

function mountComposable() {
  let value!: ReturnType<typeof useProviderHealth>
  const wrapper = mount(defineComponent({
    setup() {
      value = useProviderHealth()
      return () => h('div')
    },
  }))
  return { wrapper, value: () => value }
}

describe('useProviderHealth', () => {
  beforeEach(() => {
    mocks.liveSnapshot.value = null
    mocks.health.mockReset()
    mocks.checkHealth.mockReset()
  })

  it('uses the System Live health snapshot without requesting the REST fallback', async () => {
    const live = snapshot({ primary: entry('primary') })
    mocks.liveSnapshot.value = { v: 1, provider_health: live }
    const mounted = mountComposable()
    await flushPromises()

    expect(mounted.value().snapshot.value).toEqual(live)
    expect(mounted.value().healthOf('primary')?.status).toBe('up')
    expect(mounted.value().isSelectable('primary')).toBe(true)
    expect(mocks.health).not.toHaveBeenCalled()
    mounted.wrapper.unmount()
  })

  it('loads a REST health snapshot when System Live has no health field', async () => {
    const rest = snapshot({ 'config:llm:backup': entry('backup', 'degraded') })
    mocks.health.mockResolvedValue(rest)
    mocks.liveSnapshot.value = { v: 1, provider_health: undefined }
    const mounted = mountComposable()
    await flushPromises()
    await nextTick()

    expect(mocks.health).toHaveBeenCalledOnce()
    expect(mounted.value().snapshot.value).toEqual(rest)
    expect(mounted.value().isSelectable('config:llm:backup')).toBe(true)
    mounted.wrapper.unmount()
  })

  it('manual checks refresh the shared snapshot and make Down providers unselectable', async () => {
    const checked = entry('primary', 'down')
    mocks.health.mockResolvedValue(snapshot({}))
    mocks.checkHealth.mockResolvedValue(checked)
    const mounted = mountComposable()
    await flushPromises()

    await expect(mounted.value().checkNow('primary')).resolves.toEqual(checked)
    expect(mounted.value().healthOf('primary')).toEqual(checked)
    expect(mounted.value().isSelectable('primary')).toBe(false)
    expect(mocks.checkHealth).toHaveBeenCalledWith('primary')
    mounted.wrapper.unmount()
  })
})
