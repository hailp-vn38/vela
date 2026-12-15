import { flushPromises, mount } from '@vue/test-utils'
import { describe, expect, it } from 'vitest'

import SubagentCreateModal from './SubagentCreateModal.vue'

async function mountWithId(id: string) {
  const wrapper = mount(SubagentCreateModal, {
    props: {
      open: true,
      initialFlowId: 'daily',
      revision: 1,
      providers: [],
      skills: [],
    },
  })
  await wrapper.get('[data-subagent-id-input]').setValue(id)
  await wrapper.get('[data-subagent-description-input]').setValue('Helper')
  await wrapper.get('[data-subagent-prompt-textarea]').setValue('You help.')
  await flushPromises()
  return wrapper
}

describe('SubagentCreateModal reserved ids', () => {
  it('does not allow the removed built-in id cloud_worker', async () => {
    const wrapper = await mountWithId('cloud_worker')

    expect(wrapper.get('[data-subagent-create-submit]').attributes('disabled')).toBeDefined()
  })

  it('allows an id that is not reserved', async () => {
    const wrapper = await mountWithId('cloud_helper')

    expect(wrapper.get('[data-subagent-create-submit]').attributes('disabled')).toBeUndefined()
  })
})
