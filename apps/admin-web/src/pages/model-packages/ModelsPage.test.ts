import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { ModelPackageItem } from '@/api/models'

import ModelsPage from './ModelsPage.vue'

const modelsApi = vi.hoisted(() => ({
  list: vi.fn(),
  download: vi.fn(),
  cancel: vi.fn(),
  remove: vi.fn(),
}))

vi.mock('@/api/models', () => ({ modelsApi }))

function item(overrides: Partial<ModelPackageItem>): ModelPackageItem {
  return {
    adapter: 'silero_onnx',
    type: 'vad',
    display_name: 'Silero VAD',
    revision: 'r1',
    state: 'not_installed',
    disk_bytes: null,
    progress: null,
    error: null,
    used_by: [],
    ...overrides,
  }
}

function mountPage() {
  return mount(ModelsPage, { global: { stubs: { DirectoryHero: true, ConfirmDialog: true } } })
}

describe('ModelsPage', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    for (const mock of Object.values(modelsApi)) mock.mockReset()
  })
  afterEach(() => vi.useRealTimers())

  it('starts a download and polls until the package is installed', async () => {
    modelsApi.list
      .mockResolvedValueOnce([item({})])
      .mockResolvedValueOnce([item({ state: 'downloading', progress: { downloaded_bytes: 2048, files_done: 0, current_file: 'silero_vad.onnx', current_file_bytes: 50, current_file_expected_bytes: 100 } })])
      .mockResolvedValue([item({ state: 'installed', disk_bytes: 2048 })])
    modelsApi.download.mockResolvedValue(item({ state: 'downloading' }))

    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-model-download]').trigger('click')
    await flushPromises()

    expect(modelsApi.download).toHaveBeenCalledWith('silero_onnx')
    expect(wrapper.get('[data-model-state]').attributes('data-model-state')).toBe('downloading')
    expect(wrapper.text()).toContain('silero_vad.onnx')
    expect(wrapper.text()).toContain('50%')

    await vi.advanceTimersByTimeAsync(1000)
    await flushPromises()

    expect(wrapper.get('[data-model-state]').attributes('data-model-state')).toBe('installed')
    expect(wrapper.find('[data-model-remove]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('blocks removing a model that providers still use', async () => {
    modelsApi.list.mockResolvedValue([item({ state: 'installed', disk_bytes: 10, used_by: ['vad_1'] })])

    const wrapper = mountPage()
    await flushPromises()

    expect(wrapper.get('[data-model-remove]').attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain('vad_1')
    wrapper.unmount()
  })
})
