import { afterEach, describe, expect, it, vi } from 'vitest'

import { newsApi } from './news'

function json(value: unknown, status = 200) {
  return new Response(JSON.stringify(value), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })
}

describe('newsApi', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('requests filtered articles, detail, latest run, and accepts a manual refresh', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json({ items: [], page: 1, page_size: 20, total: 0 }))
      .mockResolvedValueOnce(json({ id: 8, markdown: '# Story', markdown_translated_lang: 'vi' }))
      .mockResolvedValueOnce(json({ id: 3, trigger: 'manual', status: 'running', started_at: 10, finished_at: null, stats: { articles_added: 2 } }))
      .mockResolvedValueOnce(json({ accepted: true, run_id: null }, 202))
    vi.stubGlobal('fetch', fetchMock)

    const articles = await newsApi.articles({ topic: 'world news', source: 4, q: 'climate', page: 2 })
    const detail = await newsApi.article(8)
    const run = await newsApi.latestRun()
    const refreshed = await newsApi.refresh()

    expect(articles.total).toBe(0)
    expect(detail.markdown).toBe('# Story')
    expect(run?.status).toBe('running')
    expect(refreshed.accepted).toBe(true)
    expect(refreshed.run_id).toBeNull()
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      expect.stringContaining('/api/admin/news/articles?topic=world+news&source=4&q=climate&page=2'),
      expect.stringContaining('/api/admin/news/articles/8'),
      expect.stringContaining('/api/admin/news/runs/latest'),
      expect.stringContaining('/api/admin/news/refresh'),
    ])
    expect((fetchMock.mock.calls[3]?.[1] as RequestInit).method).toBe('POST')
  })

  it('manages source, topic, and schedule settings with the server wire fields', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json([{ id: 1, name: 'Wire', rss_url: 'https://wire.example/feed', topic_id: 2, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: 'article', created_at: 1, details_ready: 45, details_attempted: 50 }]))
      .mockResolvedValueOnce(json([{ id: 2, slug: 'world', name: 'World' }]))
      .mockResolvedValueOnce(json({ refresh_times: ['06:00'], timezone: 'UTC', target_language: 'vi', llm_enabled: true }))
      .mockResolvedValueOnce(json({ id: 1, name: 'Wire Updated' }))
      .mockResolvedValueOnce(json({ id: 2, slug: 'world', name: 'World News' }))
      .mockResolvedValueOnce(json({ refresh_times: ['07:30'], timezone: 'Asia/Ho_Chi_Minh', target_language: 'vi', llm_enabled: false }))
    vi.stubGlobal('fetch', fetchMock)

    const sources = await newsApi.sources()
    const topics = await newsApi.topics()
    const settings = await newsApi.settings()
    await newsApi.updateSource(1, { name: 'Wire Updated', content_selector: 'main', fetch_detail: true })
    await newsApi.updateTopic(2, { name: 'World News' })
    await newsApi.updateSettings({ refresh_times: ['07:30'], timezone: 'Asia/Ho_Chi_Minh', target_language: 'vi', llm_enabled: false })

    expect(sources[0]?.content_selector).toBe('article')
    expect(sources[0]?.fetch_detail).toBe(true)
    expect(topics[0]?.slug).toBe('world')
    expect(settings.refresh_times).toEqual(['06:00'])
    expect(fetchMock.mock.calls.slice(3).map(([url]) => url)).toEqual([
      expect.stringContaining('/api/admin/news/sources/1'),
      expect.stringContaining('/api/admin/news/topics/2'),
      expect.stringContaining('/api/admin/news/settings'),
    ])
    expect((fetchMock.mock.calls[3]?.[1] as RequestInit).method).toBe('PUT')
    expect(JSON.parse((fetchMock.mock.calls[3]?.[1] as RequestInit).body as string)).toEqual({ name: 'Wire Updated', content_selector: 'main', fetch_detail: true })
    expect(JSON.parse((fetchMock.mock.calls[5]?.[1] as RequestInit).body as string)).toMatchObject({ timezone: 'Asia/Ho_Chi_Minh', llm_enabled: false })
  })

  it('creates, tests, and deletes feeds and topics through their admin endpoints', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(json({ id: 1, name: 'Wire', rss_url: 'https://wire.example/feed', topic_id: 2, language: 'en', enabled: true, translate: 'auto', fetch_detail: true, content_selector: null, created_at: 1, details_ready: 45, details_attempted: 50 }, 201))
      .mockResolvedValueOnce(json([{ url: 'https://wire.example/story', title: 'Story', summary: '', published_at: null }]))
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
      .mockResolvedValueOnce(json({ id: 2, slug: 'world', name: 'World' }, 201))
      .mockResolvedValueOnce(new Response(null, { status: 204 }))
    vi.stubGlobal('fetch', fetchMock)

    const sourceInput = { name: 'Wire', rss_url: 'https://wire.example/feed', topic_id: 2, language: 'en', enabled: true, translate: 'auto' as const, fetch_detail: true, content_selector: null }
    const source = await newsApi.createSource(sourceInput)
    const feedItems = await newsApi.testSource(sourceInput.rss_url)
    await newsApi.deleteSource(source.id)
    const topic = await newsApi.createTopic({ slug: 'world', name: 'World' })
    await newsApi.deleteTopic(topic.id)

    expect(feedItems[0]?.title).toBe('Story')
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      expect.stringContaining('/api/admin/news/sources'),
      expect.stringContaining('/api/admin/news/sources/test'),
      expect.stringContaining('/api/admin/news/sources/1'),
      expect.stringContaining('/api/admin/news/topics'),
      expect.stringContaining('/api/admin/news/topics/2'),
    ])
    expect((fetchMock.mock.calls[0]?.[1] as RequestInit).method).toBe('POST')
    expect((fetchMock.mock.calls[2]?.[1] as RequestInit).method).toBe('DELETE')
    expect((fetchMock.mock.calls[4]?.[1] as RequestInit).method).toBe('DELETE')
  })
})
