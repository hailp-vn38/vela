import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'

import { ApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiKey } from '@/api/types/inference-api'
import { setLocale } from '@/composables/useI18n'

import InferenceApiKeysPage from './InferenceApiKeysPage.vue'

const activeKey: InferenceApiKey = {
  id: 'key_1',
  name: 'Cursor',
  key_prefix: 'vela-sk-AbCd',
  enabled: true,
  revision: 3,
  created_at: 1793000000,
  updated_at: 1793000000,
  last_used_at: null,
  revoked_at: null,
}

const revokedKey: InferenceApiKey = {
  ...activeKey,
  id: 'key_2',
  name: 'Old laptop',
  key_prefix: 'vela-sk-ZyXw',
  enabled: false,
  revision: 1,
  revoked_at: 1793000500,
}

function makeRouter() {
  const stub = { template: '<div />' }
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/inference-api', name: 'inference-api', component: stub },
      { path: '/inference-api/keys', name: 'inference-api-keys', component: InferenceApiKeysPage },
      { path: '/inference-api/usage', name: 'inference-api-usage', component: stub },
      { path: '/inference-api/reference', name: 'inference-api-reference', component: stub },
    ],
  })
}

async function mountPage(path = '/inference-api/keys') {
  const router = makeRouter()
  await router.push(path)
  await router.isReady()
  const wrapper = mount(InferenceApiKeysPage, {
    global: { plugins: [router], stubs: { Teleport: true } },
  })
  await flushPromises()
  return { wrapper, router }
}

function mockKeys(keys: InferenceApiKey[] = [activeKey]) {
  return vi.spyOn(inferenceApi, 'listKeys').mockResolvedValue({ keys })
}

describe('Inference API Keys page', () => {
  beforeEach(() => {
    setLocale('vi')
    vi.restoreAllMocks()
  })

  it('lists keys with mono prefix, status badge and a never-used marker', async () => {
    mockKeys([activeKey, { ...activeKey, id: 'key_3', name: 'Script', enabled: false }, revokedKey])
    const { wrapper } = await mountPage()

    const rows = wrapper.findAll('[data-key-row]')
    expect(rows).toHaveLength(3)
    expect(wrapper.get('[data-key-row="key_1"] code').text()).toBe('vela-sk-AbCd…')
    expect(wrapper.get('[data-key-row="key_1"] [data-status-badge]').text()).toBe('Hoạt động')
    expect(wrapper.get('[data-key-row="key_3"] [data-status-badge]').text()).toBe('Tắt')
    expect(wrapper.get('[data-key-row="key_1"]').text()).toContain('Chưa dùng')
    wrapper.unmount()
  })

  it('shows the empty state with a create button when there are no keys', async () => {
    mockKeys([])
    const { wrapper } = await mountPage()

    expect(wrapper.get('[data-testid="keys-empty"]').text()).toContain('Chưa có Inference API Key')
    await wrapper.get('[data-action="create-key-empty"]').trigger('click')
    expect(wrapper.find('[data-input="key-name"]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('filters rows by name and reports when nothing matches', async () => {
    mockKeys([activeKey, { ...activeKey, id: 'key_3', name: 'Script' }])
    const { wrapper } = await mountPage()

    await wrapper.get('[data-input="key-search"]').setValue('cur')
    await new Promise((resolve) => setTimeout(resolve, 170))
    await flushPromises()
    expect(wrapper.findAll('[data-key-row]').map((row) => row.attributes('data-key-row'))).toEqual(['key_1'])

    await wrapper.get('[data-input="key-search"]').setValue('zzz')
    await new Promise((resolve) => setTimeout(resolve, 170))
    await flushPromises()
    expect(wrapper.get('[data-testid="keys-no-match"]').text()).toContain('zzz')
    wrapper.unmount()
  })

  it('reloads with include_revoked when the toggle is switched on', async () => {
    const listKeys = mockKeys([activeKey])
    const { wrapper } = await mountPage()
    expect(listKeys).toHaveBeenLastCalledWith({ includeRevoked: false })

    listKeys.mockResolvedValue({ keys: [activeKey, revokedKey] })
    await wrapper.get('[data-toggle="include-revoked"]').setValue(true)
    await flushPromises()

    expect(listKeys).toHaveBeenLastCalledWith({ includeRevoked: true })
    expect(wrapper.get('[data-key-row="key_2"] [data-status-badge]').text()).toBe('Đã thu hồi')
    expect(wrapper.get('[data-key-row="key_2"] [data-status-badge]').classes()).toContain('line-through')
    wrapper.unmount()
  })

  it('opens the create modal from ?create=1 and removes the query', async () => {
    mockKeys([activeKey])
    const { wrapper, router } = await mountPage('/inference-api/keys?create=1')

    expect(wrapper.find('[data-input="key-name"]').exists()).toBe(true)
    expect(router.currentRoute.value.query.create).toBeUndefined()
    wrapper.unmount()
  })

  it('creates a key, reveals the secret once and clears it when closed', async () => {
    mockKeys([activeKey])
    const createKey = vi.spyOn(inferenceApi, 'createKey').mockResolvedValue({
      key: { ...activeKey, id: 'key_9', name: 'cursor-laptop', key_prefix: 'vela-sk-NeW1' },
      secret: 'vela-sk-NeW1secretvalue',
    })
    const { wrapper } = await mountPage()

    await wrapper.get('[data-action="create-key"]').trigger('click')
    const submit = wrapper.get('[data-action="submit-create"]')
    expect(submit.attributes('disabled')).toBeDefined()

    await wrapper.get('[data-input="key-name"]').setValue('cursor-laptop')
    expect(wrapper.get('[data-name-counter]').text()).toBe('13/64')
    await wrapper.get('#create-key-form').trigger('submit')
    await flushPromises()

    expect(createKey).toHaveBeenCalledWith({ name: 'cursor-laptop' })
    expect((wrapper.get('[data-secret-input]').element as HTMLInputElement).value).toBe('vela-sk-NeW1secretvalue')
    expect(wrapper.find('[data-key-row="key_9"]').exists()).toBe(true)

    await wrapper.get('[data-acknowledge]').setValue(true)
    await wrapper.get('[data-action="done"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-secret-input]').exists()).toBe(false)
    expect(wrapper.html()).not.toContain('vela-sk-NeW1secretvalue')
    wrapper.unmount()
  })

  it('keeps the create button disabled for names longer than 64 characters', async () => {
    mockKeys([activeKey])
    const { wrapper } = await mountPage()

    await wrapper.get('[data-action="create-key"]').trigger('click')
    await wrapper.get('[data-input="key-name"]').setValue('a'.repeat(65))

    expect(wrapper.get('[data-action="submit-create"]').attributes('disabled')).toBeDefined()
    expect(wrapper.get('[data-name-counter]').text()).toBe('65/64')
    wrapper.unmount()
  })

  it('renames with If-Match using the current revision', async () => {
    mockKeys([activeKey])
    const updateKey = vi.spyOn(inferenceApi, 'updateKey').mockResolvedValue({
      key: { ...activeKey, name: 'Cursor desktop', revision: 4 },
    })
    const { wrapper } = await mountPage()

    await wrapper.get('[data-key-actions="key_1"] button').trigger('click')
    await wrapper.get('[data-action="rename"]').trigger('click')
    await wrapper.get('[data-input="rename-key"]').setValue('Cursor desktop')
    await wrapper.get('#rename-key-form').trigger('submit')
    await flushPromises()

    expect(updateKey).toHaveBeenCalledWith('key_1', { name: 'Cursor desktop' }, 3)
    expect(wrapper.get('[data-key-row="key_1"]').text()).toContain('Cursor desktop')
    wrapper.unmount()
  })

  it('reloads the list when a rename hits a 409 revision conflict', async () => {
    const listKeys = mockKeys([activeKey])
    vi.spyOn(inferenceApi, 'updateKey').mockRejectedValue(new ApiError('conflict', 409, 'revision_conflict'))
    const { wrapper } = await mountPage()
    expect(listKeys).toHaveBeenCalledTimes(1)

    await wrapper.get('[data-key-actions="key_1"] button').trigger('click')
    await wrapper.get('[data-action="rename"]').trigger('click')
    await wrapper.get('#rename-key-form').trigger('submit')
    await flushPromises()

    expect(listKeys).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })

  it('turns a key off optimistically using its revision', async () => {
    mockKeys([activeKey])
    const updateKey = vi.spyOn(inferenceApi, 'updateKey').mockResolvedValue({
      key: { ...activeKey, enabled: false, revision: 4 },
    })
    const { wrapper } = await mountPage()

    await wrapper.get('[data-key-actions="key_1"] button').trigger('click')
    await wrapper.get('[data-action="toggle"]').trigger('click')
    await flushPromises()

    expect(updateKey).toHaveBeenCalledWith('key_1', { enabled: false }, 3)
    expect(wrapper.get('[data-key-row="key_1"] [data-status-badge]').text()).toBe('Tắt')
    wrapper.unmount()
  })

  it('rolls a toggle back when the server rejects it', async () => {
    mockKeys([activeKey])
    vi.spyOn(inferenceApi, 'updateKey').mockRejectedValue(new ApiError('boom', 500, 'internal'))
    const { wrapper } = await mountPage()

    await wrapper.get('[data-key-actions="key_1"] button').trigger('click')
    await wrapper.get('[data-action="toggle"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-key-row="key_1"] [data-status-badge]').text()).toBe('Hoạt động')
    wrapper.unmount()
  })

  it('revokes only after the destructive confirmation names the key', async () => {
    mockKeys([activeKey])
    const revokeKey = vi.spyOn(inferenceApi, 'revokeKey').mockResolvedValue(undefined)
    const { wrapper } = await mountPage()

    await wrapper.get('[data-key-actions="key_1"] button').trigger('click')
    await wrapper.get('[data-action="revoke"]').trigger('click')
    expect(revokeKey).not.toHaveBeenCalled()
    expect(wrapper.text()).toContain('Thu hồi key “Cursor”?')
    expect(wrapper.text()).toContain('vela-sk-AbCd…')

    const confirm = wrapper.findAll('button').find((button) => button.text() === 'Thu hồi' && !button.attributes('data-action'))
    expect(confirm).toBeDefined()
    await confirm!.trigger('click')
    await flushPromises()

    expect(revokeKey).toHaveBeenCalledWith('key_1')
    expect(wrapper.find('[data-key-row="key_1"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('keeps a revoked key visible as revoked when the toggle is on, and offers only View usage', async () => {
    mockKeys([revokedKey])
    const { wrapper } = await mountPage()
    await wrapper.get('[data-toggle="include-revoked"]').setValue(true)
    await flushPromises()

    await wrapper.get('[data-key-actions="key_2"] button').trigger('click')
    expect(wrapper.find('[data-action="rename"]').exists()).toBe(false)
    expect(wrapper.find('[data-action="revoke"]').exists()).toBe(false)
    expect(wrapper.find('[data-action="view-usage"]').exists()).toBe(true)
    wrapper.unmount()
  })
})
