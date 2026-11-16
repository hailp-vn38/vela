import { expect, test } from '@playwright/test'
import type { Reminder } from '../src/api/reminders'
import { mockSystem } from './fixtures/system'

for (const display of [
  { name: 'desktop', width: 1440, height: 1000, locale: 'en', theme: 'light' },
  { name: 'mobile', width: 390, height: 844, locale: 'vi', theme: 'dark' },
] as const) {
  test(`agent reminders: create, edit and delete including Assistant on ${display.name}`, async ({ page }) => {
    await page.setViewportSize({ width: display.width, height: display.height })
    await mockSystem(page)
    await page.addInitScript(({ locale, theme }) => {
      localStorage.setItem('voice-agent-admin-locale', locale)
      localStorage.setItem('voice-agent-admin-theme', theme)
    }, display)
    await page.route('**/api/admin/assistant/push-credentials', route => route.fulfill({ status: 409, json: { error: { code: 'push_disabled' } } }))
    const failures: string[] = []
    page.on('pageerror', error => failures.push(error.message))
    const devices = [
      { device_id: 'kitchen', name: 'Kitchen speaker', enabled: true, kind: 'physical' },
      { device_id: 'assistant', name: 'Assistant', enabled: true, kind: 'web_assistant' },
    ]
    const due = Date.now() + 7_200_000
    const rows: Reminder[] = [
      { id: 'physical-one', device_id: 'kitchen', message: 'Take the cake out of the oven', due_at_ms: due, timezone: 'UTC', status: 'pending', row_revision: 7, schedule_revision: 1, sync_status: 'acked' },
      { id: 'assistant-one', device_id: 'assistant', message: 'Review the weekly plan with Assistant', due_at_ms: due + 1_800_000, timezone: 'UTC', status: 'pending', row_revision: 3, schedule_revision: 1, sync_status: 'wake_on_due' },
    ]
    const mutations: { method: string; device: string; message?: string }[] = []
    await page.route('**/api/admin/agents**', async route => {
      const request = route.request()
      const url = new URL(request.url())
      const path = url.pathname
      if (path === '/api/admin/agents') return route.fulfill({ json: { items: [{ key: 'home', name: 'Home companion', description: 'A little help around the house', enabled: true, revision: 1 }], total: 1 } })
      if (path.endsWith('/templates')) return route.fulfill({ json: { items: [], total: 0, revision: 1 } })
      if (path === '/api/admin/agents/home/reminders') {
        const status = url.searchParams.get('status')
        const device = url.searchParams.get('device_id')
        const items = rows.filter(item => (!status || status === item.status) && (!device || device === item.device_id))
        const kpi = Object.fromEntries(['pending', 'completed', 'cancelled', 'expired'].map(state => [state, rows.filter(item => item.status === state && (!device || device === item.device_id)).length]))
        return route.fulfill({ json: { items, total: items.length, page: 1, page_size: 50, has_more: false, kpi, devices, device_page: 1, device_has_more: false } })
      }
      const match = path.match(/^\/api\/admin\/agents\/home\/devices\/([^/]+)\/reminders(?:\/([^/]+))?(\/cancel)?$/)
      if (match) {
        const device = match[1]!
        const id = match[2]
        expect(request.headers()['idempotency-key']).toBeTruthy()
        const input = request.postDataJSON()
        mutations.push({ method: request.method(), device, message: input.message })
        if (!id) {
          const item = { ...rows[0]!, id: 'new-one', device_id: device, message: input.message, status: 'pending', row_revision: 1, due_at_ms: Date.now() + input.delay_seconds * 1000 }
          rows.push(item)
          return route.fulfill({ status: 201, json: item })
        }
        const item = rows.find(row => row.id === id)!
        expect(request.headers()['if-match']).toBe(`"${item.row_revision}"`)
        item.row_revision++
        if (match[3]) item.status = 'cancelled'
        else item.message = input.message
        return route.fulfill({ json: item })
      }
      return route.fulfill({ json: { items: [], total: 0 } })
    })
    await page.goto('/agents/home')
    await page.locator('#studio-tab-reminders').click()
    const board = page.locator('.reminders-board')
    await expect(board.locator('[data-reminder]')).toHaveCount(2)
    await expect(board.locator('[data-reminder="assistant-one"]')).toContainText('Assistant')
    await expect(board.locator('[data-filter="device"] option[value="assistant"]')).toHaveText('Assistant')
    await expect(board.locator('[data-action="edit"]')).toHaveCount(2)
    await expect(board.locator('[data-action="delete"]')).toHaveCount(2)
    await expect(board.locator('[data-reminder="assistant-one"] .rb-device-tag')).toHaveAttribute('href', '/system/assistant')
    await board.locator('[data-filter="device"]').selectOption('assistant')
    await expect(board.locator('[data-reminder]')).toHaveCount(1)
    await expect(board.locator('[data-reminder="assistant-one"]')).toBeVisible()
    await board.locator('[data-filter="device"]').selectOption('')
    await expect(board.locator('[data-reminder]')).toHaveCount(2)
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
    await page.screenshot({ path: `/tmp/agent-reminders-${display.name}.png`, fullPage: true })

    await board.locator('[data-reminder="assistant-one"] [data-action="edit"]').click()
    let dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Assistant')
    await dialog.locator('[data-field="message"]').fill('Edited Assistant reminder')
    await page.screenshot({ path: `/tmp/agent-reminders-editor-${display.name}.png`, fullPage: true })
    await dialog.locator('[data-action="save"]').click()
    await expect(dialog).toBeHidden()
    await expect(board.locator('[data-reminder="assistant-one"]')).toContainText('Edited Assistant reminder')
    expect(mutations.at(-1)).toMatchObject({ method: 'PATCH', device: 'assistant' })

    await board.locator('[data-reminder="physical-one"] [data-action="delete"]').click()
    dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Take the cake out of the oven')
    expect(mutations).toHaveLength(1)
    await dialog.getByRole('button', { name: display.locale === 'vi' ? 'Xoá' : 'Delete', exact: true }).click()
    await expect(board.locator('[data-reminder="physical-one"]')).toHaveCount(0)
    await board.locator('[data-status="cancelled"]').click()
    await expect(board.locator('[data-reminder="physical-one"]')).toBeVisible()
    await expect(board.locator('[data-action="edit"]')).toHaveCount(0)

    await board.locator('[data-action="create"]').click()
    dialog = page.getByRole('dialog')
    await dialog.locator('[data-field="device"]').selectOption('assistant')
    await dialog.locator('[data-field="message"]').fill('New reminder for Assistant')
    await dialog.locator('[data-minutes="5"]').click()
    await dialog.locator('[data-action="save"]').click()
    await expect(dialog).toBeHidden()
    await expect(board.locator('[data-status="pending"]')).toHaveAttribute('aria-pressed', 'true')
    await expect(board.locator('[data-reminder="new-one"]')).toContainText('New reminder for Assistant')
    expect(mutations.at(-1)).toMatchObject({ method: 'POST', device: 'assistant', message: 'New reminder for Assistant' })
    expect(failures).toEqual([])
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  })
}
