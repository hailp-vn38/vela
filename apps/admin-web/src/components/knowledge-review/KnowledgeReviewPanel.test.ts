import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { setLocale } from '@/composables/useI18n'
import KnowledgeReviewPanel from './KnowledgeReviewPanel.vue'

const api = vi.hoisted(() => ({ list: vi.fn(), accept: vi.fn(), reject: vi.fn() }))
vi.mock('@/api/knowledge-reviews', () => ({ knowledgeReviewsApi: api }))

const source = 'sources/trading/smc/a.md'
const review = {
  source_rel_path: source,
  sections_total: 20,
  sections_covered: 18,
  findings: [{ kind: 'missing', page: 'wiki/concepts/fvg.md', quote: 'the entry table', detail: 'Add the entry table.' }],
}

describe('KnowledgeReviewPanel', () => {
  beforeEach(() => {
    setLocale('en')
    Object.values(api).forEach(mock => mock.mockReset())
  })

  it('stays hidden while no review needs a person', async () => {
    api.list.mockResolvedValue([])
    const wrapper = mount(KnowledgeReviewPanel)
    await flushPromises()
    expect(wrapper.find('[data-knowledge-reviews]').exists()).toBe(false)
  })

  it('shows the findings and sends them back for repair', async () => {
    api.list.mockResolvedValueOnce([review]).mockResolvedValueOnce([])
    const wrapper = mount(KnowledgeReviewPanel)
    await flushPromises()
    for (const text of [source, '18/20', 'Missing', 'wiki/concepts/fvg.md', 'Add the entry table.']) {
      expect(wrapper.text()).toContain(text)
    }
    await wrapper.get('[data-review-reject]').trigger('click')
    await flushPromises()
    expect(api.reject).toHaveBeenCalledWith(source)
    expect(wrapper.find('[data-knowledge-reviews]').exists()).toBe(false)
  })

  it('keeps the review on screen when accepting fails', async () => {
    api.list.mockResolvedValue([review])
    api.accept.mockRejectedValue(new Error('offline'))
    const wrapper = mount(KnowledgeReviewPanel)
    await flushPromises()
    await wrapper.get('[data-review-accept]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    expect(wrapper.findAll('[data-knowledge-review]')).toHaveLength(1)
  })
})
