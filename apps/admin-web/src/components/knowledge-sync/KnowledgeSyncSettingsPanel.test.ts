import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { setLocale } from '@/composables/useI18n'
import KnowledgeSyncSettingsPanel from './KnowledgeSyncSettingsPanel.vue'

const api = vi.hoisted(() => ({
  view: vi.fn(),
  configure: vi.fn(),
  disable: vi.fn(),
  deployKey: vi.fn(),
  createDeployKey: vi.fn(),
  testRemote: vi.fn(),
}))
vi.mock('@/api/knowledge-sync', () => ({ knowledgeSyncApi: api }))

const configuration = { remote_url: 'git@github.com:o/wiki.git', branch: 'main', auto: false, interval_min: 5 }

describe('KnowledgeSyncSettingsPanel', () => {
  beforeEach(() => {
    setLocale('en')
    Object.values(api).forEach(mock => mock.mockReset())
    api.deployKey.mockResolvedValue({ public_key: 'ssh-ed25519 AAAA', fingerprint: 'SHA256:x' })
  })

  it('saves remote, branch and schedule with the deploy key section', async () => {
    api.view.mockResolvedValue({
      status: { type: 'disabled', reason: 'not_configured' },
      configuration: { ...configuration, managed_by_config: false },
      deploy_key: null,
    })
    api.configure.mockResolvedValue({ type: 'syncing' })
    const wrapper = mount(KnowledgeSyncSettingsPanel)
    await flushPromises()

    expect(wrapper.get<HTMLInputElement>('[data-sync-remote]').element.value).toBe(configuration.remote_url)
    expect(wrapper.find('[data-testid="sync-deploy-key"]').exists()).toBe(true)
    await wrapper.get('[data-sync-auto]').setValue(true)
    await wrapper.get('form').trigger('submit')
    await flushPromises()

    expect(api.configure).toHaveBeenCalledWith({ ...configuration, auto: true })
    expect(wrapper.text()).toContain('Sync settings saved.')
  })

  it('shows config.toml settings read-only', async () => {
    api.view.mockResolvedValue({
      status: { type: 'idle', last_sync: null, ahead: 0, behind: 0 },
      configuration: { ...configuration, auto: true, managed_by_config: true },
      deploy_key: null,
    })
    const wrapper = mount(KnowledgeSyncSettingsPanel)
    await flushPromises()

    expect(wrapper.find('form').exists()).toBe(false)
    expect(wrapper.text()).toContain('config.toml')
    expect(wrapper.text()).toContain(configuration.remote_url)
  })

  it('shows a typed error when saving fails', async () => {
    api.view.mockResolvedValue({
      status: { type: 'disabled', reason: 'not_configured' },
      configuration: { ...configuration, managed_by_config: false },
      deploy_key: null,
    })
    api.configure.mockRejectedValue({ code: 'sync_unrelated_history' })
    const wrapper = mount(KnowledgeSyncSettingsPanel)
    await flushPromises()
    await wrapper.get('form').trigger('submit')
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('history this vault does not share')
  })
})
