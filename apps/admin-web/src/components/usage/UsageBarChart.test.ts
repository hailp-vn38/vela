import { mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it } from 'vitest'

import { setLocale } from '@/composables/useI18n'

import UsageBarChart from './UsageBarChart.vue'
import type { UsageChartPoint } from './usageFormat'

const series: UsageChartPoint[] = [
  { period_start: 1793000000, counts: { requests: 3, failures: 1, input_tokens: 1200, output_tokens: 300 } },
  { period_start: 1793003600, counts: { requests: 5, failures: 0, input_tokens: 4000, output_tokens: 800 } },
]

describe('UsageBarChart', () => {
  beforeEach(() => setLocale('en'))

  it('renders one labelled column per bucket', () => {
    const wrapper = mount(UsageBarChart, { props: { series, bucket: 'hour', locale: 'en' } })

    const columns = wrapper.findAll('g[tabindex="0"]')
    expect(columns).toHaveLength(2)
    expect(columns[1].attributes('aria-label')).toContain('5')
  })

  it('shows a tooltip with time, tokens, requests and failures on hover and hides it on leave', async () => {
    const wrapper = mount(UsageBarChart, { props: { series, bucket: 'hour', locale: 'en' } })

    expect(wrapper.find('[data-usage-tooltip]').exists()).toBe(false)
    await wrapper.findAll('g[tabindex="0"]')[0].trigger('mouseenter')
    const tooltip = wrapper.get('[data-usage-tooltip]').text()
    expect(tooltip).toContain('1,200')
    expect(tooltip).toContain('300')
    expect(tooltip).toContain('3')
    expect(tooltip).toContain('1')

    await wrapper.findAll('g[tabindex="0"]')[0].trigger('mouseleave')
    expect(wrapper.find('[data-usage-tooltip]').exists()).toBe(false)
  })

  it('shows the same tooltip when a column receives keyboard focus', async () => {
    const wrapper = mount(UsageBarChart, { props: { series, bucket: 'day', locale: 'en' } })

    await wrapper.findAll('g[tabindex="0"]')[1].trigger('focus')
    expect(wrapper.get('[data-usage-tooltip]').text()).toContain('4,000')

    await wrapper.findAll('g[tabindex="0"]')[1].trigger('blur')
    expect(wrapper.find('[data-usage-tooltip]').exists()).toBe(false)
  })

  it('labels the y axis with compact numbers', () => {
    const wrapper = mount(UsageBarChart, { props: { series, bucket: 'hour', locale: 'en' } })

    const labels = wrapper.findAll('text').map((node) => node.text())
    expect(labels).toContain('4.8K')
  })
})
