import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { setLocale, translate } from '@/composables/useI18n'

import SecretRevealModal from './SecretRevealModal.vue'

const secret = 'vela-sk-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789'

function mountModal(open = true) {
  return mount(SecretRevealModal, {
    props: { open, title: 'Key “cursor” đã sẵn sàng', secret },
    global: { stubs: { Teleport: true } },
  })
}

function escape() {
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
}

function setClipboard(value: unknown) {
  Object.defineProperty(navigator, 'clipboard', { value, configurable: true })
}

describe('SecretRevealModal', () => {
  beforeEach(() => {
    setLocale('vi')
  })

  afterEach(() => {
    setClipboard(undefined)
    vi.restoreAllMocks()
  })

  it('shows the secret in a read-only field', () => {
    const wrapper = mountModal()

    expect(wrapper.get('[data-secret-input]').element).toHaveProperty('value', secret)
    expect(wrapper.get('[data-secret-input]').attributes('readonly')).toBeDefined()
    wrapper.unmount()
  })

  it('cannot be dismissed with Esc, the backdrop or the close button until the key is acknowledged', async () => {
    const wrapper = mountModal()

    escape()
    await flushPromises()
    const closeLabel = translate('common.closeDialog')
    const closeButtons = wrapper.findAll('button').filter((button) => button.attributes('aria-label') === closeLabel)
    expect(closeButtons).toHaveLength(2)
    for (const button of closeButtons) {
      expect(button.attributes('disabled')).toBeDefined()
      await button.trigger('click')
    }

    expect(wrapper.emitted('close')).toBeUndefined()
    expect(wrapper.find('[data-secret-input]').exists()).toBe(true)
    wrapper.unmount()
  })

  it('keeps Xong disabled until the checkbox is ticked, then closes', async () => {
    const wrapper = mountModal()
    const done = wrapper.get('[data-action="done"]')
    expect(done.attributes('disabled')).toBeDefined()

    await wrapper.get('[data-acknowledge]').setValue(true)
    expect(wrapper.get('[data-action="done"]').attributes('disabled')).toBeUndefined()

    escape()
    await flushPromises()
    expect(wrapper.emitted('close')).toHaveLength(1)

    await wrapper.get('[data-action="done"]').trigger('click')
    expect(wrapper.emitted('close')).toHaveLength(2)
    wrapper.unmount()
  })

  it('copies the secret through the clipboard API and confirms briefly', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    setClipboard({ writeText })
    const wrapper = mountModal()

    await wrapper.get('[data-action="copy-secret"]').trigger('click')
    await flushPromises()

    expect(writeText).toHaveBeenCalledWith(secret)
    expect(wrapper.get('[data-action="copy-secret"]').text()).toContain('Đã copy ✓')
    expect(wrapper.find('[data-copy-hint]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('falls back to a selected field and a keyboard hint without a clipboard API', async () => {
    setClipboard(undefined)
    const wrapper = mountModal()

    await wrapper.get('[data-action="copy-secret"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[data-copy-hint]').text()).toContain('Ctrl+C')
    wrapper.unmount()
  })

  it('resets the acknowledgement when it is opened again', async () => {
    const wrapper = mountModal()
    await wrapper.get('[data-acknowledge]').setValue(true)

    await wrapper.setProps({ open: false })
    await wrapper.setProps({ open: true })

    expect((wrapper.get('[data-acknowledge]').element as HTMLInputElement).checked).toBe(false)
    expect(wrapper.get('[data-action="done"]').attributes('disabled')).toBeDefined()
    wrapper.unmount()
  })

  it('renders nothing when closed', () => {
    const wrapper = mountModal(false)

    expect(wrapper.find('[data-secret-input]').exists()).toBe(false)
    wrapper.unmount()
  })
})
