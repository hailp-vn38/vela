import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'

import type { DeviceFirmware } from '@/api/types/firmware'
import { setLocale } from '@/composables/useI18n'
import DeviceFirmwareCard from './DeviceFirmwareCard.vue'

const api = vi.hoisted(() => ({ releases: vi.fn(), device: vi.fn(), install: vi.fn(), cancel: vi.fn() }))
vi.mock('@/api/firmware', () => ({ firmwareApi: api }))

const base: DeviceFirmware = {
  device_id: 'd1', name: null, version: '2.5.1', build_id: 'old', board_type: 'a', board_name: 'a', updatable: 1,
  poll_seconds: null, reported_at: 1_760_000_000, release_id: null, state: null, attempts: 0, error: null, updated_at: null,
}
const release = { id: 'a-new', board_type: 'a', board_name: 'a', version: '2.5.2', build_id: 'new', artifacts: [] }

function render() {
  return mount(DeviceFirmwareCard, { props: { deviceId: 'd1' }, global: { stubs: { RouterLink: true } } })
}

beforeEach(() => {
  setLocale('en')
  vi.clearAllMocks()
  api.releases.mockResolvedValue([release, { ...release, id: 'b-new', board_name: 'b' }, { ...release, id: 'a-old', build_id: 'old' }])
})

it('installs a matching build and says when it will happen', async () => {
  api.device.mockResolvedValue(base)
  api.install.mockResolvedValue({ ...base, release_id: 'a-new', state: 'waiting' })
  api.cancel.mockResolvedValue(base)
  const wrapper = render()
  await flushPromises()
  expect(wrapper.findAll('option').map(option => option.attributes('value'))).toEqual(['', 'a-new'])
  await wrapper.get('select').setValue('a-new')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.install).toHaveBeenCalledWith('d1', 'a-new')
  expect(wrapper.get('[data-firmware-state]').text()).toContain('when the device restarts')
  expect(wrapper.find('form').exists()).toBe(false)
  await wrapper.get('[data-firmware-cancel]').trigger('click')
  await flushPromises()
  expect(wrapper.find('[data-firmware-state]').exists()).toBe(false)
  wrapper.unmount()
})

it('explains a failed update and retries it', async () => {
  api.device.mockResolvedValue({ ...base, release_id: 'a-new', state: 'failed', error: 'install_failed', attempts: 3 })
  api.install.mockResolvedValue({ ...base, release_id: 'a-new', state: 'waiting', poll_seconds: 900 })
  const wrapper = render()
  await flushPromises()
  expect(wrapper.get('[data-firmware-state]').text()).toContain('went back to its old build')
  await wrapper.get('[data-firmware-retry]').trigger('click')
  await flushPromises()
  expect(api.install).toHaveBeenCalledWith('d1', 'a-new')
  expect(wrapper.get('[data-firmware-state]').text()).toContain('when the device is idle')
  wrapper.unmount()
})
