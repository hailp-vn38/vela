import { expect, test } from '@playwright/test'
import { mockOverview } from './fixtures/overview'

test('a healthy workspace opens with its live conversations and server readings', async ({ page }) => {
  await mockOverview(page)
  await page.goto('/overview')
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('2 conversations under way.')
  await expect(page.locator('[data-stage="llm"]')).toContainText('Flash Lite')
  await expect(page.locator('[data-stage="llm"]')).toContainText('412 ms')
  await expect(page.getByTestId('overview-usage')).toContainText('2.8M')
  await expect(page.getByTestId('overview-server')).toContainText('23.4%')
  // An agent without a device is a suggestion, not a problem.
  await expect(page.getByTestId('overview-attention').getByRole('link')).toHaveText(['Agent Lễ tân văn phòng has no device yet'])
})

test('a stage without a ready provider breaks the signal and is listed first', async ({ page }) => {
  await mockOverview(page, { broken: true })
  await page.goto('/overview')
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('1 thing needs a look.')
  await expect(page.locator('[data-stage="tts"]')).toHaveAttribute('data-connected', 'false')
  await expect(page.locator('[data-stage="asr"]')).toHaveAttribute('data-connected', 'true')
  await expect(page.getByTestId('overview-attention').getByRole('link').first()).toHaveText('Provider Supertonic Voice is unavailable')
})

test('the page fits a phone without sideways scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 })
  await mockOverview(page, { locale: 'vi' })
  await page.goto('/overview')
  await expect(page.locator('[data-stage="llm"]')).toContainText('Flash Lite')
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(375)
})
