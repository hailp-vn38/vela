import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { DeviceFirmware, FirmwareRelease } from '@/api/types/firmware'
import { setLocale } from '@/composables/useI18n'
import FirmwarePage from './FirmwarePage.vue'

const api = vi.hoisted(() => ({ releases: vi.fn(), devices: vi.fn(), install: vi.fn(), uploadFile: vi.fn(), remove: vi.fn(), file: vi.fn() }))
vi.mock('@/api/firmware', () => ({ firmwareApi: api }))
vi.mock('@/composables/useNotify', () => ({ useErrorToast: vi.fn() }))

const release: FirmwareRelease = {
  id: 'board-a-0202', board_type: 'board-a', board_name: 'board-a', version: '2.5.2', build_id: '02'.repeat(32), chip_id: 9,
  source_revision: null, created_at: 1_760_000_000, artifacts: [{ kind: 'ota', size: 2_097_152, sha256: '' }],
  devices_running: 1, devices_pending: 0,
}

function device(id: string, over: Partial<DeviceFirmware> = {}): DeviceFirmware {
  return {
    device_id: id, name: null, version: '2.5.1', build_id: '01', board_type: 'board-a', board_name: 'board-a', updatable: 1,
    poll_seconds: 3600, reported_at: 1, release_id: null, state: null, attempts: 0, error: null, updated_at: null, ...over,
  }
}

function render() {
  return mount(FirmwarePage, { global: { stubs: { RouterLink: true, Teleport: true, HeroScene: true } } })
}

async function choose(wrapper: ReturnType<typeof render>, files: File[]) {
  const input = wrapper.get('[data-firmware-files]')
  Object.defineProperty(input.element, 'files', { value: files, configurable: true })
  await input.trigger('change')
  await flushPromises()
}

describe('FirmwarePage', () => {
  beforeEach(() => {
    setLocale('en')
    vi.clearAllMocks()
    api.releases.mockResolvedValue([release])
    api.devices.mockResolvedValue([])
  })

  it('offers a release only to devices with its board that can take it', async () => {
    api.devices.mockResolvedValue([
      device('ready'), device('current', { build_id: release.build_id }),
      device('usb-only', { updatable: 0 }), device('other', { board_name: 'board-b' }),
    ])
    const wrapper = render()
    await flushPromises()
    await wrapper.get(`[data-firmware-release="${release.id}"] button`).trigger('click')
    const boxes = wrapper.findAll<HTMLInputElement>('[data-firmware-device]')
    expect(boxes.map(box => [box.element.value, box.element.disabled])).toEqual([['ready', false], ['current', true], ['usb-only', true]])

    await boxes[0]!.setValue(true)
    await wrapper.get('[data-firmware-install]').trigger('click')
    await flushPromises()
    expect(api.install.mock.calls).toEqual([['ready', release.id]])
    wrapper.unmount()
  })

  it('uploads the files the manifest names and the manifest last', async () => {
    api.uploadFile.mockResolvedValue(release)
    const wrapper = render()
    await flushPromises()
    const manifest = new File([JSON.stringify({ artifacts: [{ file: 'app.bin' }] })], 'manifest.json')
    await choose(wrapper, [manifest, new File(['log'], 'build.log'), new File(['app'], 'app.bin')])
    await vi.waitFor(() => expect(wrapper.text()).toContain('Uploaded 2.5.2 for board-a'))
    expect(api.uploadFile.mock.calls.map(([, file]) => file.name)).toEqual(['app.bin', 'manifest.json'])
    expect(new Set(api.uploadFile.mock.calls.map(([id]) => id)).size).toBe(1)

    await choose(wrapper, [manifest])
    await vi.waitFor(() => expect(wrapper.get('[role="alert"]').text()).toContain('app.bin'))
    expect(api.uploadFile).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })
})
