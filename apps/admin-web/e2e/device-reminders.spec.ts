import { expect, test } from '@playwright/test'
import type { Reminder } from '../src/api/reminders'
import type { AdminDevice } from '../src/api/types/devices'
import { mockSystem } from './fixtures/system'

test.use({ timezoneId: 'Asia/Ho_Chi_Minh' })
for (const display of [
  { name: 'desktop', width: 1440, height: 1000, locale: 'en', theme: 'light', kind: 'physical' },
  { name: 'mobile', width: 390, height: 844, locale: 'vi', theme: 'dark', kind: 'physical' },
  { name: 'assistant', width: 390, height: 844, locale: 'vi', theme: 'dark', kind: 'web_assistant' },
] as const) {
  test(`device reminders: bound quick editor, history, edit and delete on ${display.name}`, async ({ page }) => {
    await page.setViewportSize({ width: display.width, height: display.height })
    await mockSystem(page)
    await page.addInitScript(({ locale, theme }) => {
      localStorage.setItem('voice-agent-admin-locale', locale)
      localStorage.setItem('voice-agent-admin-theme', theme)
    }, display)
    await page.route('**/api/admin/assistant/push-credentials', route => route.fulfill({ status: 409, json: { error: { code: 'push_disabled' } } }))
    const device: AdminDevice = { id: 1, device_id: display.kind === 'physical' ? 'kitchen' : 'assistant', name: display.kind === 'physical' ? 'Kitchen speaker' : 'Assistant', kind: display.kind, enabled: 1, agent_key: 'home', template_key: null, description: 'A reminder where you need it', metadata_json: null, memory_mode: 'off', revision: 1, ws_online: false, direct_tts_supported: false }
    const due = Date.now() + 3_600_000
    const rows: Reminder[] = [
      { id: 'first', device_id: device.device_id, message: 'Take the cake out of the oven', due_at_ms: due, timezone: 'Asia/Ho_Chi_Minh', status: 'pending', row_revision: 4, schedule_revision: 6, sync_status: 'wake_on_due' },
      { id: 'second', device_id: device.device_id, message: 'Water the plants by the window', due_at_ms: due + 86_400_000, timezone: 'Asia/Ho_Chi_Minh', status: 'pending', row_revision: 2, schedule_revision: 6, sync_status: 'acked' },
      { id: 'finished', device_id: device.device_id, message: 'Already played reminder', due_at_ms: due - 86_400_000, timezone: 'Asia/Ho_Chi_Minh', status: 'completed', row_revision: 3, schedule_revision: 6, sync_status: 'acked' },
    ]
    const failures: string[] = []
    page.on('pageerror', error => failures.push(error.message))
    let pickerRequests = 0
    await page.route('**/api/admin/agents/*/reminders**', route => { pickerRequests++; return route.fulfill({ status: 500, json: {} }) })
    const mutations: { method: string; input: Record<string, unknown> }[] = []
    await page.route('**/api/admin/devices**', async route => {
      const request = route.request()
      const url = new URL(request.url())
      if (url.pathname === '/api/admin/devices') return route.fulfill({ json: { items: [device], total: 1, page: 1, page_size: 100 } })
      if (url.pathname === `/api/admin/devices/${device.device_id}`) return route.fulfill({ json: device })
      const match = url.pathname.match(/^\/api\/admin\/devices\/([^/]+)\/reminders(?:\/([^/]+))?(\/cancel)?$/)
      if (!match) return route.fulfill({ status: 404, json: {} })
      expect(match[1]).toBe(device.device_id)
      if (request.method() === 'GET') {
        const status = url.searchParams.get('status')
        const items = rows.filter(item => !status || item.status === status)
        return route.fulfill({ json: { items, total: items.length, page: 1, page_size: 50, has_more: false, schedule_summary: { schedule_revision: 6, last_acked_revision: 4, session_connected: false, reminder_capable: null } } })
      }
      expect(request.headers()['idempotency-key']).toBeTruthy()
      const input = request.postDataJSON()
      mutations.push({ method: request.method(), input })
      if (!match[2]) {
        const created = { ...rows[0]!, id: 'created', row_revision: 1, message: input.message, due_at_ms: Date.now() + input.delay_seconds * 1000 }
        rows.push(created)
        return route.fulfill({ status: 201, json: created })
      }
      const item = rows.find(row => row.id === match[2])!
      expect(request.headers()['if-match']).toBe(`"${item.row_revision}"`)
      if (match[3]) item.status = 'cancelled'
      else { item.message = input.message; expect(input.scheduled_at).toBeUndefined() }
      item.row_revision++
      return route.fulfill({ json: item })
    })
    await page.goto(`/devices/${device.device_id}`)
    const board = page.locator('.device-reminders')
    await expect(board).toBeVisible()
    await board.scrollIntoViewIfNeeded()
    await expect(board.locator('[data-reminder]')).toHaveCount(2)
    await expect(board.locator('.dr-target')).toContainText(device.name!)
    await expect(board.locator('.rb-day')).toHaveCount(2)
    await expect(board.locator('[data-action="edit"]')).toHaveCount(2)
    await expect.poll(() => board.evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
    await board.screenshot({ path: `/tmp/device-reminders-${display.name}.png` })

    await board.locator('[data-reminder="first"] [data-action="edit"]').click()
    let dialog = page.getByRole('dialog')
    await expect(dialog).toContainText(device.name!)
    await expect(dialog.locator('[data-field="device"]')).toHaveCount(0)
    await expect(dialog.locator('[data-field="at"]')).toHaveAttribute('type', 'datetime-local')
    await dialog.locator('[data-field="message"]').fill('Updated device reminder')
    await dialog.locator('[data-action="save"]').click()
    await expect(dialog).toBeHidden()
    await expect(board.locator('[data-reminder="first"]')).toContainText('Updated device reminder')
    expect(mutations.at(-1)).toMatchObject({ method: 'PATCH', input: { message: 'Updated device reminder' } })

    await board.locator('[data-status="completed"]').click()
    await expect(board.locator('[data-reminder="finished"]')).toBeVisible()
    await expect(board.locator('[data-action="edit"]')).toHaveCount(0)
    await board.locator('[data-action="create"]').click()
    dialog = page.getByRole('dialog')
    await expect(dialog).toContainText(device.name!)
    await expect(dialog.locator('[data-field="device"]')).toHaveCount(0)
    await dialog.locator('[data-field="message"]').fill('Drink a glass of water')
    await dialog.locator('[data-minutes="5"]').click()
    await expect(dialog.locator('[data-mode="relative"]')).toHaveAttribute('aria-pressed', 'true')
    await expect(dialog.locator('[data-minutes="5"]')).toHaveAttribute('aria-pressed', 'true')
    await page.screenshot({ path: `/tmp/device-reminders-editor-${display.name}.png`, animations: 'disabled' })
    await dialog.locator('[data-action="save"]').click()
    await expect(dialog).toBeHidden()
    await expect(board.locator('[data-status="pending"]')).toHaveAttribute('aria-pressed', 'true')
    await expect(board.locator('[data-reminder="created"]')).toContainText('Drink a glass of water')
    expect(mutations.at(-1)?.input).toMatchObject({ message: 'Drink a glass of water', delay_seconds: 300 })

    await board.locator('[data-reminder="created"] [data-action="delete"]').click()
    dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Drink a glass of water')
    expect(mutations).toHaveLength(2)
    await dialog.getByRole('button', { name: display.locale === 'vi' ? 'Xoá' : 'Delete', exact: true }).click()
    await expect(board.locator('[data-reminder="created"]')).toHaveCount(0)
    await board.locator('[data-status="cancelled"]').click()
    await expect(board.locator('[data-reminder="created"]')).toBeVisible()
    await expect(board.locator('[data-action="delete"]')).toHaveCount(0)
    expect(pickerRequests).toBe(0)
    expect(failures).toEqual([])
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  })
}
