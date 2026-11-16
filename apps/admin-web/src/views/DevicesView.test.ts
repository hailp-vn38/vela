import { flushPromises, shallowMount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { setLocale } from '@/composables/useI18n'
import type { AdminDevice } from '@/api/types/devices'
import DevicesView from './DevicesView.vue'

const api = vi.hoisted(() => ({ list: vi.fn(), remove: vi.fn() }))
const store = vi.hoisted(() => ({
  agents: [],
  revisions: { agents: {} },
  getAgent: vi.fn(() => undefined),
  getTemplatesForAgent: vi.fn(() => []),
  getEffectiveDeviceTemplate: vi.fn(() => undefined),
  claimDeviceEnrollment: vi.fn(),
  refreshAll: vi.fn(),
}))

vi.mock('@/api/devices', () => ({ devicesApi: api }))
vi.mock('@/stores/admin', () => ({ useAdminStore: () => store }))
vi.mock('@/composables/useNotify', () => ({ useErrorToast: vi.fn() }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

function device(deviceId: string, enabled: number, state: string): AdminDevice {
  return {
    id: enabled ? 1 : 2,
    device_id: deviceId,
    agent_key: 'home',
    template_key: null,
    name: deviceId,
    description: null,
    metadata_json: null,
    memory_mode: 'off',
    enabled,
    revision: 1,
    presence: { state, last_seen_at: null },
  }
}

describe('DevicesView admission filter', () => {
  beforeEach(() => {
    setLocale('en')
    vi.clearAllMocks()
    api.list.mockResolvedValue({
      items: [device('enabled-but-offline', 1, 'offline'), device('blocked-but-ready', 0, 'reachable')],
      total: 2,
    })
  })

  it('filters by admission independently of Device Presence', async () => {
    const wrapper = shallowMount(DevicesView, {
      global: {
        stubs: {
          DeviceCard: {
            props: ['device'],
            template: '<li data-device-card>{{ device.deviceId }}:{{ device.admission }}</li>',
          },
        },
      },
    })

    try {
      await flushPromises()
      expect(wrapper.findAll('[data-device-card]').map((item) => item.text())).toEqual([
        'enabled-but-offline:enabled',
        'blocked-but-ready:blocked',
      ])

      const [, enabledFilter, blockedFilter] = wrapper.findAll('.directory-chip')
      await enabledFilter!.trigger('click')
      expect(wrapper.findAll('[data-device-card]').map((item) => item.text())).toEqual([
        'enabled-but-offline:enabled',
      ])

      await blockedFilter!.trigger('click')
      expect(wrapper.findAll('[data-device-card]').map((item) => item.text())).toEqual([
        'blocked-but-ready:blocked',
      ])
    } finally {
      wrapper.unmount()
    }
  })
})
