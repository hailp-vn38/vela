import { expect, test } from '@playwright/test'
import { mockSystem } from './fixtures/system'

const usage = {
  range: '24h', bucket: 'hour',
  totals: { requests: 0, failures: 0, unknown_usage: 0, input_tokens: 0, output_tokens: 0, cached_input_tokens: 0, reasoning_tokens: 0 },
  series: [], by_key: [], by_model: [],
}

test('Sidebar opens the Inference API overview, reference, keys and usage pages', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await mockSystem(page)
  await page.route('**/api/admin/inference-api/**', async route => {
    const path = new URL(route.request().url()).pathname
    if (path.endsWith('/status')) return route.fulfill({ json: { status: { enabled: true, base_path: '/v1', key_count: 0, model_count: 0 } } })
    if (path.endsWith('/keys')) return route.fulfill({ json: { keys: [] } })
    if (path.endsWith('/models')) return route.fulfill({ json: { models: [] } })
    if (path.endsWith('/usage')) return route.fulfill({ json: { usage } })
    return route.fulfill({ status: 404, json: { error: { code: 'unexpected_test_route' } } })
  })

  await page.goto('/')
  await page.locator('a[href="/inference-api"]').first().click()
  await page.waitForURL('**/inference-api')
  await expect(page.getByRole('heading', { name: 'Inference API' }).first()).toBeVisible()

  await page.locator('a[href="/inference-api/reference"]').first().click()
  await page.waitForURL('**/inference-api/reference')

  await page.locator('a[href="/inference-api/keys"]').first().click()
  await page.waitForURL('**/inference-api/keys')

  await page.locator('a[href="/inference-api/usage"]').first().click()
  await page.waitForURL('**/inference-api/usage')
})
