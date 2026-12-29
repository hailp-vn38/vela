import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'
import KnowledgeSyncDeployKey from './KnowledgeSyncDeployKey.vue'
import type { SyncDeployKey } from './sync'

describe('KnowledgeSyncDeployKey', () => {
  it('creates a deploy key, links to GitHub and tests the connection', async () => {
    const key: SyncDeployKey = { public_key: 'ssh-ed25519 AAAAkey vela-wiki-sync', fingerprint: 'SHA256:abc' }
    const calls: string[] = []
    const backend = {
      deployKey: async () => null,
      createDeployKey: async (rotate: boolean) => { calls.push(`create:${rotate}`); return key },
      testRemote: async (remote: string, branch: string) => {
        calls.push(`test:${remote}:${branch}`)
        return { branch_exists: false }
      },
    }
    const wrapper = mount(KnowledgeSyncDeployKey, {
      props: { backend, remoteUrl: 'git@github.com:vela/wiki.git', branch: 'main' },
    })
    await flushPromises()

    expect(wrapper.text()).toContain('no deploy key')
    await wrapper.findAll('button').at(-1)!.trigger('click')
    await flushPromises()
    expect(wrapper.get('textarea').element.value).toBe(key.public_key)
    expect(wrapper.get('a').attributes('href')).toBe('https://github.com/vela/wiki/settings/keys/new')

    await wrapper.findAll('button').find(button => button.text() === 'Test connection')!.trigger('click')
    await flushPromises()
    expect(calls).toEqual(['create:false', 'test:git@github.com:vela/wiki.git:main'])
    expect(wrapper.text()).toContain('first sync creates it')
    wrapper.unmount()
  })
})
