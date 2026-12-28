import { flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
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
  detail_status: 'ready' as const,
  detail_error: null as string | null,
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

async function mountPage(path = '/news') {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/news', name: 'news', component: NewsPage },
      { path: '/news/settings', component: { template: '<div />' } },
      { path: '/news/articles/:articleId', name: 'news-article', component: { template: '<div />' } },
    ],
  })
  await router.push(path)
  return mount(NewsPage, { global: { plugins: [router] } })
}

describe('NewsPage.vue', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(newsApi.articles).mockResolvedValue({ items: [article, untranslatedArticle], page: 1, page_size: 20, total: 2 })
    vi.mocked(newsApi.sources).mockResolvedValue([{ id: 3, name: 'Vela News', rss_url: 'https://news.example/feed', topic_id: 5, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: null, created_at: 1, details_ready: 45, details_attempted: 50 }])
    vi.mocked(newsApi.topics).mockResolvedValue([{ id: 5, slug: 'world', name: 'World' }])
    vi.mocked(newsApi.latestRun).mockResolvedValue(run)
    vi.mocked(newsApi.refresh).mockResolvedValue({ accepted: true, run_id: null })
  })

  it('labels how much of each article was fetched', async () => {
    const items = [
      article,
      { ...article, id: 43, detail_status: 'failed' as const, detail_error: 'http_403' },
      { ...article, id: 44, detail_status: 'summary_only' as const },
    ]
    vi.mocked(newsApi.articles).mockResolvedValue({ items, page: 1, page_size: 20, total: 3 })
    const wrapper = await mountPage()
    await flushPromises()

    const labels = items.map(item => wrapper.get(`[data-testid="news-detail-status-${item.id}"]`).text())
    expect(labels[1]).toContain('403')
    expect(new Set(labels).size).toBe(3)
    wrapper.unmount()
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('shows the filtered article list, translation marker, latest run, and settings link', async () => {
    const wrapper = await mountPage()
    await flushPromises()

    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Translated headline')
    expect(wrapper.find('[data-testid="news-article-41"]').text()).toContain('Vela News')
    expect(wrapper.find('[data-testid="news-translated-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-original-marker"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="news-latest-run"]').text()).toContain('Completed')
    expect(wrapper.find('[data-testid="news-settings-link"]').attributes('href')).toBe('/news/settings')
    expect(newsApi.articles).toHaveBeenCalledWith({ topic: undefined, source: undefined, q: undefined, page: 1 }, expect.any(AbortSignal))

    wrapper.unmount()
  })

  it('shows a cover image only for articles that have one', async () => {
    vi.mocked(newsApi.articles).mockResolvedValue({ items: [{ ...article, image_url: 'https://news.example/cover.jpg' }, untranslatedArticle], page: 1, page_size: 20, total: 2 })
    const wrapper = await mountPage()
    await flushPromises()

    expect(wrapper.find('[data-testid="news-article-41"] [data-testid="news-article-cover"]').attributes('src')).toBe('https://news.example/cover.jpg')
    expect(wrapper.find('[data-testid="news-article-42"] [data-testid="news-article-cover"]').exists()).toBe(false)

    wrapper.unmount()
  })

  it('switches topics immediately and preserves applied source and text filters', async () => {
    const wrapper = await mountPage()
    await flushPromises()

    await wrapper.get('[data-testid="news-filter-source"]').setValue('3')
    await wrapper.get('[data-testid="news-filter-query"]').setValue('climate')
    await wrapper.get('[data-testid="news-filter-form"]').trigger('submit')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: undefined, source: 3, q: 'climate', page: 1 }, expect.any(AbortSignal))

    await wrapper.get('[data-testid="news-filter-query"]').setValue('unsubmitted draft')
    const [allTopics, world] = wrapper.findAll('nav button')
    await world!.trigger('click')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: 'world', source: 3, q: 'climate', page: 1 }, expect.any(AbortSignal))
    expect(wrapper.get('#news-feed-heading').text()).toBe('World')
    expect(wrapper.get('[data-testid="news-article-41"]').attributes('href')).toBe('/news/articles/41?source=3&q=climate&topic=world')
    expect(world!.attributes('aria-pressed')).toBe('true')
    expect(allTopics!.attributes('aria-pressed')).toBe('false')

    await allTopics!.trigger('click')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: undefined, source: 3, q: 'climate', page: 1 }, expect.any(AbortSignal))
    expect(wrapper.get('#news-feed-heading').text()).toBe('All topics')
    expect(allTopics!.attributes('aria-pressed')).toBe('true')
    wrapper.unmount()
  })

  it('loads each API page, carries its URL into the article, and resets it when changing filters', async () => {
    vi.mocked(newsApi.articles).mockImplementation(async ({ page } = {}) => ({
      items: [page === 2 ? untranslatedArticle : article],
      page: page ?? 1,
      page_size: 20,
      total: 21,
    }))
    const wrapper = await mountPage('/news?source=3&q=climate')
    await flushPromises()

    const pagination = wrapper.get('nav[aria-label="News pages"]')
    const [previous, next] = pagination.findAll('button')
    expect(previous!.attributes('disabled')).toBeDefined()
    await next!.trigger('click')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: undefined, source: 3, q: 'climate', page: 2 }, expect.any(AbortSignal))
    expect(pagination.text()).toContain('Page 2 of 2')
    expect(next!.attributes('disabled')).toBeDefined()
    expect(wrapper.get('[data-testid="news-article-42"]').attributes('href')).toBe('/news/articles/42?source=3&q=climate&page=2')

    await previous!.trigger('click')
    await flushPromises()
    expect(pagination.text()).toContain('Page 1 of 2')
    await next!.trigger('click')
    await flushPromises()

    await wrapper.findAll('nav[aria-labelledby="news-topics-heading"] button')[1]!.trigger('click')
    await flushPromises()
    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: 'world', source: 3, q: 'climate', page: 1 }, expect.any(AbortSignal))
    await next!.trigger('click')
    await flushPromises()

    await wrapper.get('[data-testid="news-filter-query"]').setValue('weather')
    await wrapper.get('[data-testid="news-filter-form"]').trigger('submit')
    await flushPromises()
    expect(newsApi.articles).toHaveBeenLastCalledWith({ topic: 'world', source: 3, q: 'weather', page: 1 }, expect.any(AbortSignal))
    wrapper.unmount()
  })

  it('redirects an out-of-range URL to the last available page', async () => {
    vi.mocked(newsApi.articles).mockResolvedValueOnce({ items: [], page: 9, total: 21, page_size: 20 })
      .mockResolvedValueOnce({ items: [untranslatedArticle], page: 2, total: 21, page_size: 20 })
    const wrapper = await mountPage('/news?page=9')
    await flushPromises()

    expect(newsApi.articles).toHaveBeenNthCalledWith(1, { topic: undefined, source: undefined, q: undefined, page: 9 }, expect.any(AbortSignal))
    expect(newsApi.articles).toHaveBeenNthCalledWith(2, { topic: undefined, source: undefined, q: undefined, page: 2 }, expect.any(AbortSignal))
    expect(wrapper.get('nav[aria-label="News pages"]').text()).toContain('Page 2 of 2')
    wrapper.unmount()
  })

  it('ignores the previous run and reloads after the long manual run finishes', async () => {
    const wrapper = await mountPage()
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
    expect(wrapper.get('[data-testid="news-latest-run"]').text()).toContain('Completed')

    wrapper.unmount()
  })

  it('follows the active run returned when refresh is coalesced', async () => {
    const wrapper = await mountPage()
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
    expect(wrapper.get('[data-testid="news-latest-run"]').text()).toContain('Completed')
    wrapper.unmount()
  })

  it('releases the refresh button if the server never finishes the run', async () => {
    const wrapper = await mountPage()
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
