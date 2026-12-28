import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { newsApi } from '@/api/news'
import NewsSettingsPage from './NewsSettingsPage.vue'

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
    llmProviders: vi.fn(),
    updateSettings: vi.fn(),
  },
}))

describe('NewsSettingsPage.vue', () => {
  const mountPage = () => mount(NewsSettingsPage, { global: { stubs: { RouterLink: true } } })

  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(newsApi.sources).mockResolvedValue([
      { id: 3, name: 'Vela News', rss_url: 'https://news.example/feed', topic_id: 5, language: 'en', enabled: true, translate: 'auto', fetch_detail: false, content_selector: 'article', created_at: 1, details_ready: 45, details_attempted: 50 },
    ])
    vi.mocked(newsApi.topics).mockResolvedValue([{ id: 5, slug: 'world', name: 'World' }])
    vi.mocked(newsApi.settings).mockResolvedValue({ refresh_times: ['06:00', '18:00'], timezone: 'UTC', target_language: 'vi', llm_enabled: true, llm_provider: '', retention_days: 90 })
    vi.mocked(newsApi.llmProviders).mockResolvedValue([{ key: 'openai_primary', name: 'openai_primary', model: 'gpt-x', is_default: true }, { key: 'backup', name: 'Backup', model: 'small', is_default: false }])
    vi.mocked(newsApi.updateSource).mockResolvedValue({ id: 3, name: 'Vela News', rss_url: 'https://news.example/feed', topic_id: 5, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: 'main', created_at: 1, details_ready: 45, details_attempted: 50 })
    vi.mocked(newsApi.updateTopic).mockResolvedValue({ id: 5, slug: 'world', name: 'World News' })
    vi.mocked(newsApi.updateSettings).mockResolvedValue({ refresh_times: ['07:30'], timezone: 'Asia/Ho_Chi_Minh', target_language: 'vi', llm_enabled: false, llm_provider: 'backup', retention_days: 3 })
    vi.mocked(newsApi.testSource).mockResolvedValue([{ url: 'https://news.example/story', title: 'Feed story', summary: '', published_at: null }])
  })

  afterEach(() => vi.unstubAllGlobals())

  it('edits source detail extraction, topics, and collection settings', async () => {
    const wrapper = mountPage()
    await flushPromises()

    expect(wrapper.get('[data-testid="news-source-content-selector-3"]').element).toHaveProperty('value', 'article')
    expect(wrapper.get('[data-testid="news-source-translate-3"]').element).toHaveProperty('tagName', 'SELECT')
    await wrapper.get('[data-testid="news-source-content-selector-3"]').setValue('main')
    await wrapper.get('[data-testid="news-source-fetch-detail-3"]').setValue(true)
    await wrapper.get('[data-testid="news-source-feed-test-3"]').trigger('click')
    await flushPromises()
    expect(newsApi.testSource).toHaveBeenCalledWith('https://news.example/feed')
    expect(wrapper.get('[data-testid="news-source-feed-result-3"]').text()).toContain('Feed story')
    await wrapper.get('[data-testid="news-source-save-3"]').trigger('click')
    await flushPromises()
    expect(newsApi.updateSource).toHaveBeenCalledWith(3, expect.objectContaining({ content_selector: 'main', fetch_detail: true }))

    await wrapper.get('[data-testid="news-topic-name-5"]').setValue('World News')
    await wrapper.get('[data-testid="news-topic-save-5"]').trigger('click')
    await flushPromises()
    expect(newsApi.updateTopic).toHaveBeenCalledWith(5, expect.objectContaining({ name: 'World News' }))

    await wrapper.get('[data-testid="news-refresh-time-remove-0"]').trigger('click')
    expect(wrapper.get('[data-testid="news-refresh-time-0"]').element).toHaveProperty('value', '18:00')
    expect(wrapper.get('[data-testid="news-refresh-time-remove-0"]').attributes('disabled')).toBeDefined()
    for (const [index, time] of [[1, '07:30'], [2, '18:00']] as const) {
      await wrapper.get('[data-testid="news-refresh-time-add"]').trigger('click')
      await wrapper.get(`[data-testid="news-refresh-time-${index}"]`).setValue(time)
    }
    await wrapper.get('[data-testid="news-timezone"]').setValue('Asia/Ho_Chi_Minh')
    await wrapper.get('[data-testid="news-llm-enabled"]').setValue(false)
    expect(wrapper.get('[data-testid="news-llm-provider"]').text()).toContain('Backup · small')
    await wrapper.get('[data-testid="news-llm-provider"]').setValue('backup')
    const retention = wrapper.get('[data-testid="news-retention-days"]')
    expect(retention.element).toHaveProperty('value', '90')
    expect(retention.findAll('option').map(option => option.element.value)).toEqual(['1', '2', '3', '4', '5', '6', '7', '90'])
    await retention.setValue('3')
    await wrapper.get('[data-testid="news-settings-form"]').trigger('submit')
    await flushPromises()
    expect(newsApi.updateSettings).toHaveBeenCalledWith({ refresh_times: ['07:30', '18:00'], timezone: 'Asia/Ho_Chi_Minh', target_language: 'vi', llm_enabled: false, llm_provider: 'backup', retention_days: 3 })

    wrapper.unmount()
  })

  it('creates a news source with the configured extraction fields', async () => {
    vi.mocked(newsApi.createSource).mockResolvedValue({ id: 8, name: 'New feed', rss_url: 'https://new.example/feed', topic_id: 5, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: 'main', created_at: 2, details_ready: 0, details_attempted: 0 })
    vi.mocked(newsApi.createTopic).mockResolvedValue({ id: 7, slug: 'science', name: 'Science' })
    const wrapper = mountPage()
    await flushPromises()

    await wrapper.get('[data-testid="news-source-new-name"]').setValue('New feed')
    await wrapper.get('[data-testid="news-source-new-url"]').setValue('https://new.example/feed')
    await wrapper.get('[data-testid="news-source-new-content-selector"]').setValue('main')
    await wrapper.get('[data-testid="news-source-new-fetch-detail"]').setValue(true)
    await wrapper.get('[data-testid="news-source-create-form"]').trigger('submit')
    await flushPromises()

    expect(newsApi.createSource).toHaveBeenCalledWith(expect.objectContaining({
      name: 'New feed',
      rss_url: 'https://new.example/feed',
      content_selector: 'main',
      fetch_detail: true,
    }))

    await wrapper.get('[data-testid="news-topic-new-slug"]').setValue('science')
    await wrapper.get('[data-testid="news-topic-new-name"]').setValue('Science')
    await wrapper.get('[data-testid="news-topic-create-form"]').trigger('submit')
    await flushPromises()
    expect(newsApi.createTopic).toHaveBeenCalledWith({ slug: 'science', name: 'Science' })
    wrapper.unmount()
  })

  it('shows feed test failures for a new source URL', async () => {
    vi.mocked(newsApi.testSource).mockRejectedValueOnce(new Error('feed unavailable'))
    const wrapper = mountPage()
    await flushPromises()
    await wrapper.get('[data-testid="news-source-new-url"]').setValue('https://new.example/feed')
    await wrapper.get('[data-testid="news-source-feed-test-new"]').trigger('click')
    await flushPromises()

    expect(newsApi.testSource).toHaveBeenCalledWith('https://new.example/feed')
    expect(wrapper.get('[data-testid="news-source-feed-result-new"]').text()).toContain('feed unavailable')
    wrapper.unmount()
  })
})
