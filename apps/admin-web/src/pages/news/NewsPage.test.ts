import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { newsApi } from '@/api/news'
import NewsPage from './NewsPage.vue'

vi.mock('@/api/news', () => ({
  newsApi: {
    articles: vi.fn(),
    article: vi.fn(),
    latestRun: vi.fn(),
    refresh: vi.fn(),
    sources: vi.fn(),
    createSource: vi.fn(),
    updateSource: vi.fn(),
    deleteSource: vi.fn(),
    testSource: vi.fn(),
    topics: vi.fn(),
    createTopic: vi.fn(),
    updateTopic: vi.fn(),
    deleteTopic: vi.fn(),
    settings: vi.fn(),
    updateSettings: vi.fn(),
  },
}))

const article = {
  id: 41,
  source_id: 3,
  source_name: 'Vela News',
  topic_slug: 'world',
  url: 'https://news.example/story',
  original_title: 'Original headline',
  title: 'Translated headline',
  summary: 'Summary text',
  published_at: '2026-12-01T08:00:00Z',
  discovered_at: 1796000000,
}
const untranslatedArticle = { ...article, id: 42, title: 'Original headline', original_title: 'Original headline' }

const run = {
  id: 9,
  trigger: 'scheduled',
  status: 'completed',
  started_at: 1796000000,
  finished_at: 1796000005,
  stats: { sources_succeeded: 2, sources_failed: 0, articles_found: 6, articles_added: 4, titles_translated: 4, errors: [] },
}

const stubs = {
  RouterLink: { props: ['to'], template: '<a :href="typeof to === \'string\' ? to : \'#\'"><slot /></a>' },
}

describe('NewsPage.vue', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(newsApi.articles).mockResolvedValue({ items: [article, untranslatedArticle], page: 1, page_size: 20, total: 2 })
    vi.mocked(newsApi.sources).mockResolvedValue([{ id: 3, name: 'Vela News', rss_url: 'https://news.example/feed', topic_id: 5, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: null, created_at: 1 }])
    vi.mocked(newsApi.topics).mockResolvedValue([{ id: 5, slug: 'world', name: 'World' }])
    vi.mocked(newsApi.latestRun).mockResolvedValue(run)
    vi.mocked(newsApi.refresh).mockResolvedValue({ accepted: true })
  })

  afterEach(() => vi.unstubAllGlobals())

  it('shows the filtered article list, translation marker, latest run, and settings link', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Translated headline')
    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Vela News')
    expect(wrapper.find('[data-testid="news-translated-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-original-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-latest-run"]').text()).toContain('completed')
    expect(wrapper.find('[data-testid="news-settings-link"]').attributes('href')).toBe('/news/settings')
    expect(newsApi.articles).toHaveBeenCalledWith({ topic: undefined, source: undefined, q: undefined, page: 1 }, expect.any(AbortSignal))

    wrapper.unmount()
  })

  it('submits topic, source, and text filters together', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    await wrapper.get('[data-testid="news-filter-topic"]').setValue('world')
    await wrapper.get('[data-testid="news-filter-source"]').setValue('3')
    await wrapper.get('[data-testid="news-filter-query"]').setValue('climate')
    await wrapper.get('[data-testid="news-filter-form"]').trigger('submit')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: 'world', source: 3, q: 'climate', page: 1 }, expect.any(AbortSignal))
    wrapper.unmount()
  })

  it('accepts a manual refresh and refreshes the latest run status', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()
    await wrapper.get('[data-testid="news-refresh-now"]').trigger('click')
    await flushPromises()

    expect(newsApi.refresh).toHaveBeenCalledOnce()
    expect(newsApi.latestRun).toHaveBeenCalledTimes(2)
    wrapper.unmount()
  })
})
