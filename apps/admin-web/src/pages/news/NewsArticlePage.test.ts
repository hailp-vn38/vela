import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { newsApi } from '@/api/news'
import NewsArticlePage from './NewsArticlePage.vue'

vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { articleId: '41' } }),
  RouterLink: { props: ['to'], template: '<a :href="typeof to === \'string\' ? to : \'#\'"><slot /></a>' },
}))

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
  markdown_translated_lang: 'vi',
}

describe('NewsArticlePage.vue', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('shows a loading state before rendering safe Markdown and the source link', async () => {
    let resolveArticle!: (value: typeof detail) => void
    vi.mocked(newsApi.article).mockReturnValueOnce(new Promise(resolve => { resolveArticle = resolve }))
    const wrapper = mount(NewsArticlePage)

    expect(wrapper.find('[data-testid="news-article-loading"]').attributes('role')).toBe('status')
    expect(wrapper.find('[data-testid="news-article-markdown"]').exists()).toBe(false)

    resolveArticle(detail)
    await flushPromises()

    expect(wrapper.get('h1').text()).toBe('Translated headline')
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
})
