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
  image_url: null,
}
const untranslatedArticle = { ...article, id: 42, title: 'Original headline', original_title: 'Original headline' }

const run = {
  id: 9,
  trigger: 'scheduled',
  status: 'done',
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
    vi.mocked(newsApi.refresh).mockResolvedValue({ accepted: true, run_id: null })
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('shows the filtered article list, translation marker, latest run, and settings link', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Translated headline')
    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Vela News')
    expect(wrapper.find('[data-testid="news-translated-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-original-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-latest-run"]').text()).toContain('done')
    expect(wrapper.find('[data-testid="news-settings-link"]').attributes('href')).toBe('/news/settings')
    expect(newsApi.articles).toHaveBeenCalledWith({ topic: undefined, source: undefined, q: undefined, page: 1 }, expect.any(AbortSignal))

    wrapper.unmount()
  })

  it('shows a cover image only for articles that have one', async () => {
    vi.mocked(newsApi.articles).mockResolvedValue({ items: [{ ...article, image_url: 'https://news.example/cover.jpg' }, untranslatedArticle], page: 1, page_size: 20, total: 2 })
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    expect(wrapper.find('[data-testid="news-article-41"] [data-testid="news-article-cover"]').attributes('src')).toBe('https://news.example/cover.jpg')
    expect(wrapper.find('[data-testid="news-article-42"] [data-testid="news-article-cover"]').exists()).toBe(false)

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

  it('ignores the previous run and reloads after the long manual run finishes', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    vi.useFakeTimers()
    const manualRun = { ...run, id: 10, trigger: 'manual', status: 'running' }
    const completedRun = { ...manualRun, status: 'done' }
    const previouslyRunning = { ...run, status: 'running' }
    let pollCount = 0
    vi.mocked(newsApi.latestRun).mockImplementation(async () => {
      pollCount += 1
      if (pollCount === 1) return previouslyRunning
      if (pollCount === 2) return run
      return pollCount > 121 ? completedRun : manualRun
    })

    await wrapper.get('[data-testid="news-refresh-now"]').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(121_000)
    await flushPromises()

    expect(newsApi.refresh).toHaveBeenCalledOnce()
    expect(vi.mocked(newsApi.latestRun).mock.calls.length).toBeGreaterThan(120)
    expect(newsApi.articles).toHaveBeenCalledTimes(2)
    expect(wrapper.get('[data-testid="news-latest-run"]').text()).toContain('done')

    wrapper.unmount()
  })

  it('follows the active run returned when refresh is coalesced', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    vi.useFakeTimers()
    const activeRun = { ...run, id: 10, trigger: 'manual', status: 'running' }
    vi.mocked(newsApi.refresh).mockResolvedValueOnce({ accepted: true, run_id: activeRun.id })
    vi.mocked(newsApi.latestRun)
      .mockResolvedValueOnce(run)
      .mockResolvedValueOnce(activeRun)
      .mockResolvedValueOnce({ ...activeRun, status: 'done' })

    await wrapper.get('[data-testid="news-refresh-now"]').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(1_000)
    await flushPromises()

    expect(newsApi.latestRun).toHaveBeenCalledTimes(4)
    expect(newsApi.articles).toHaveBeenCalledTimes(2)
    expect(wrapper.get('[data-testid="news-latest-run"]').text()).toContain('done')
    wrapper.unmount()
  })

  it('releases the refresh button if the server never finishes the run', async () => {
    const wrapper = mount(NewsPage, { global: { stubs } })
    await flushPromises()

    vi.useFakeTimers()
    const activeRun = { ...run, id: 10, trigger: 'manual', status: 'running' }
    let pollCount = 0
    vi.mocked(newsApi.latestRun).mockImplementation(async () => {
      pollCount += 1
      return pollCount === 1 ? run : activeRun
    })

    await wrapper.get('[data-testid="news-refresh-now"]').trigger('click')
    await flushPromises()
    await vi.advanceTimersByTimeAsync(601_000)
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('still running')
    expect(wrapper.get('[data-testid="news-refresh-now"]').attributes('disabled')).toBeUndefined()
    wrapper.unmount()
  })
})
