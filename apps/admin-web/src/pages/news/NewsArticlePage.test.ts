import { flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { newsApi } from '@/api/news'
import type { NewsArticlePage as ArticlePageResponse } from '@/api/types/news'
import NewsArticlePage from './NewsArticlePage.vue'

vi.mock('@/api/news', () => ({
  newsApi: {
    articles: vi.fn(),
    article: vi.fn(),
    articleWithoutTranslating: vi.fn(),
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

const detail = {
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
  markdown: '# Story body\n\nA **safe** article.\n\n<script>alert(1)</script>',
  markdown_translated_lang: 'vi' as string | null,
  detail_status: 'ready' as const,
  detail_error: null,
  translation_pending: false,
  ai_summary: null as string | null,
}

async function mountArticle() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/news', name: 'news', component: { template: '<div />' } },
      { path: '/news/articles/:articleId', name: 'news-article', component: NewsArticlePage },
    ],
  })
  await router.push('/news/articles/41?topic=world&q=climate')
  const wrapper = mount(NewsArticlePage, { global: { plugins: [router] } })
  return { router, wrapper }
}

describe('NewsArticlePage.vue', () => {
  beforeEach(() => {
    vi.resetAllMocks()
    vi.mocked(newsApi.articles).mockResolvedValue({ items: [], page: 1, page_size: 20, total: 0 })
    vi.mocked(newsApi.topics).mockResolvedValue([{ id: 1, slug: 'world', name: 'World' }])
  })

  it('shows a loading state before rendering safe Markdown and the source link', async () => {
    let resolveArticle!: (value: typeof detail) => void
    vi.mocked(newsApi.articleWithoutTranslating).mockReturnValueOnce(new Promise(resolve => { resolveArticle = resolve }))
    const { wrapper } = await mountArticle()

    expect(wrapper.find('[data-testid="news-article-loading"]').attributes('role')).toBe('status')
    expect(wrapper.find('[data-testid="news-article-markdown"]').exists()).toBe(false)

    resolveArticle(detail)
    await flushPromises()

    expect(wrapper.get('h1').text()).toBe('Translated headline')
    expect(wrapper.get('[data-testid="news-back-link"]').attributes('href')).toBe('/news?topic=world&q=climate')
    expect(wrapper.get('[data-testid="news-original-link"]').attributes()).toMatchObject({
      href: 'https://news.example/story',
      target: '_blank',
      rel: 'noopener noreferrer',
    })
    expect(wrapper.get('[data-testid="news-article-markdown"]').html()).toContain('<strong>safe</strong>')
    expect(wrapper.get('[data-testid="news-article-markdown"]').html()).toContain('&lt;script&gt;')
    expect(wrapper.get('[data-testid="news-article-markdown"]').html()).not.toContain('<script>')

    wrapper.unmount()
  })

  it('shows up to four other articles from the current topic and carries the list filters', async () => {
    vi.mocked(newsApi.articleWithoutTranslating).mockResolvedValue(detail)
    const otherArticles = Array.from({ length: 5 }, (_, index) => ({
      ...detail, id: 42 + index, title: `Related headline ${index + 1}`,
    }))
    const items = [detail, ...otherArticles]
    vi.mocked(newsApi.articles).mockResolvedValue({ items, page: 1, page_size: 20, total: items.length })
    const { wrapper } = await mountArticle()
    await flushPromises()

    expect(newsApi.articles).toHaveBeenCalledWith({ topic: 'world', page: 1 }, expect.any(AbortSignal))
    const links = wrapper.get('aside').findAll('a')
    expect(links.map(link => link.get('h3').text())).toEqual(otherArticles.slice(0, 4).map(item => item.title))
    expect(links[0]!.attributes('href')).toBe('/news/articles/42?topic=world&q=climate')
    expect(wrapper.get('.news-reader-topic').attributes('href')).toBe('/news?topic=world')
    expect(wrapper.get('.news-reader-topic').text()).toBe('World')
    wrapper.unmount()
  })

  it('ignores an old recommendation response after opening an article on a different topic', async () => {
    vi.mocked(newsApi.articleWithoutTranslating).mockResolvedValueOnce(detail)
      .mockResolvedValueOnce({ ...detail, id: 42, topic_slug: 'technology', title: 'New headline' })
    const oldArticle = { ...detail, id: 43, title: 'Old recommendation' }
    const newArticle = { ...detail, id: 44, topic_slug: 'technology', title: 'New recommendation' }
    let resolveOld!: (page: ArticlePageResponse) => void
    vi.mocked(newsApi.articles).mockReturnValueOnce(new Promise(resolve => { resolveOld = resolve }))
      .mockResolvedValueOnce({ items: [newArticle], page: 1, page_size: 20, total: 1 })
    const { router, wrapper } = await mountArticle()
    await flushPromises()

    expect(wrapper.get('h1').text()).toBe('Translated headline')
    await router.push('/news/articles/42')
    await flushPromises()
    resolveOld({ items: [oldArticle], page: 1, page_size: 20, total: 1 })
    await flushPromises()

    expect(wrapper.get('h1').text()).toBe('New headline')
    expect(wrapper.get('aside li').text()).toContain('New recommendation')
    expect(wrapper.get('aside').text()).not.toContain('Old recommendation')
    wrapper.unmount()
  })

  it('shows the summary and original at once, then swaps in the translation', async () => {
    const original = { ...detail, markdown: 'Original body', markdown_translated_lang: null, translation_pending: true, ai_summary: '- Every **fact**' }
    vi.mocked(newsApi.articleWithoutTranslating).mockResolvedValue(original)
    let resolveTranslation!: (value: typeof detail) => void
    vi.mocked(newsApi.article).mockReturnValueOnce(new Promise(resolve => { resolveTranslation = resolve }))
    const { wrapper } = await mountArticle()
    await flushPromises()

    expect(wrapper.get('[data-testid="news-ai-summary"]').html()).toContain('<strong>fact</strong>')
    expect(wrapper.get('[data-testid="news-article-markdown"]').text()).toBe('Original body')
    expect(wrapper.find('[data-testid="news-translation-status"]').exists()).toBe(true)

    resolveTranslation({ ...original, markdown: 'Translated body', markdown_translated_lang: 'vi', translation_pending: false })
    await flushPromises()

    expect(wrapper.get('[data-testid="news-article-markdown"]').text()).toBe('Translated body')
    expect(wrapper.find('[data-testid="news-translation-status"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('keeps the original readable when the translation fails', async () => {
    vi.mocked(newsApi.articleWithoutTranslating).mockResolvedValue({ ...detail, markdown: 'Original body', markdown_translated_lang: null, translation_pending: true })
    vi.mocked(newsApi.article).mockRejectedValueOnce(new Error('offline'))
    const { wrapper } = await mountArticle()
    await flushPromises()

    expect(wrapper.get('[data-testid="news-article-markdown"]').text()).toBe('Original body')
    expect(wrapper.find('[data-testid="news-translation-status"]').exists()).toBe(true)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    wrapper.unmount()
  })
})
