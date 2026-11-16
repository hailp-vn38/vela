import { mount, flushPromises } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import { ApiError } from '@/api/errors'
import type { AgentReminderPage } from '@/api/reminders'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import AgentReminders from './AgentReminders.vue'

const api = vi.hoisted(() => ({ listAgent: vi.fn(), cancel: vi.fn() }))
vi.mock('@/api/reminders', () => ({ remindersApi: api }))
const reminder = { id: 'r1', device_id: 'physical', message: 'Check the oven', due_at_ms: 1893542400000, timezone: 'UTC', status: 'pending', row_revision: 4, schedule_revision: 6, sync_status: 'wake_on_due' }
function fixture(overrides: Partial<AgentReminderPage> = {}): AgentReminderPage {
  return { items: [reminder], total: 1, page: 1, page_size: 50, has_more: false, kpi: { pending: 3, completed: 2, cancelled: 1, expired: 0 }, devices: [{ device_id: 'physical', name: 'Kitchen', enabled: true }], device_page: 1, device_has_more: false, ...overrides }
}
function mountPanel(agentId = 'agent') {
  return mount(AgentReminders, { props: { agentId }, global: { stubs: { RouterLink: { template: '<a><slot /></a>' }, AgentReminderEditor: true, teleport: true } } })
}
beforeEach(() => { vi.resetAllMocks(); api.listAgent.mockResolvedValue(fixture()) })

it('puts edit and delete on each pending reminder with its device name and real counts', async () => {
  const wrapper = mountPanel()
  await flushPromises()
  expect(api.listAgent.mock.calls[0]?.[1].status).toBe('pending')
  expect(wrapper.get('[data-kpi="pending"]').text()).toContain('3')
  expect(wrapper.get('[data-reminder="r1"]').text()).toContain('Kitchen')
  expect(wrapper.text()).not.toContain('Online')
  await wrapper.get('[data-action="edit"]').trigger('click')
  expect(wrapper.getComponent({ name: 'AgentReminderEditor' }).props('reminder')).toEqual(reminder)
  expect(wrapper.find('device-reminders-stub').exists()).toBe(false)
})

it('confirms deletion and uses the row revision, agent scope and same retry key', async () => {
  api.cancel.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ ...reminder, status: 'cancelled' })
  const wrapper = mountPanel()
  await flushPromises()
  await wrapper.get('[data-action="delete"]').trigger('click')
  expect(api.cancel).not.toHaveBeenCalled()
  expect(wrapper.getComponent(ConfirmDialog).props('modelValue')).toBe(true)
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('offline')
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(api.cancel.mock.calls[0]?.slice(0, 3)).toEqual(['physical', 'r1', 4])
  expect(api.cancel.mock.calls[0]?.[4]).toBe('agent')
  expect(api.cancel.mock.calls[0]?.[3]).toBe(api.cancel.mock.calls[1]?.[3])
  expect(api.listAgent).toHaveBeenCalledTimes(2)
})

it('refreshes on revision conflict and hides actions for finished reminders', async () => {
  api.cancel.mockRejectedValueOnce(new ApiError('conflict', 409, 'revision_conflict'))
  const wrapper = mountPanel()
  await flushPromises()
  await wrapper.get('[data-action="delete"]').trigger('click')
  api.listAgent.mockResolvedValue(fixture({ items: [{ ...reminder, status: 'completed', row_revision: 5 }] }))
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('changed')
  expect(wrapper.find('[data-action="edit"]').exists()).toBe(false)
  expect(wrapper.find('[data-action="delete"]').exists()).toBe(false)
})

it('keeps the selected device across picker pages and resets reminder pagination on filters', async () => {
  api.listAgent.mockResolvedValue(fixture({ device_has_more: true }))
  const wrapper = mountPanel()
  await flushPromises()
  await wrapper.get('[data-filter="device"]').setValue('physical')
  await flushPromises()
  api.listAgent.mockResolvedValue(fixture({ devices: [{ device_id: 'other', name: 'Bedroom', enabled: true }], device_page: 2 }))
  await wrapper.get('[data-action="next-devices"]').trigger('click')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1]).toMatchObject({ device_page: 2, device_id: 'physical', page: 1 })
  expect((wrapper.get('[data-filter="device"]').element as HTMLSelectElement).value).toBe('physical')
  await wrapper.get('[data-status="completed"]').trigger('click')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1]).toMatchObject({ status: 'completed', page: 1 })
})

it('ignores stale agent responses and shows loading and auth errors', async () => {
  let resolveOld!: (value: AgentReminderPage) => void
  api.listAgent.mockReturnValueOnce(new Promise<AgentReminderPage>(resolve => { resolveOld = resolve }))
  const wrapper = mountPanel('old')
  expect(wrapper.get('[role="status"]').text()).toContain('Loading')
  api.listAgent.mockRejectedValueOnce(new Error('unauthorized'))
  await wrapper.setProps({ agentId: 'next' })
  await flushPromises()
  resolveOld(fixture())
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('unauthorized')
  expect(wrapper.find('[data-reminder="r1"]').exists()).toBe(false)
})

it('keeps Assistant reminders visible and selectable with the same direct actions', async () => {
  api.listAgent.mockResolvedValue(fixture({
    items: [{ ...reminder, id: 'assistant-r1', device_id: 'studio', message: 'Assistant task' }],
    devices: [{ device_id: 'studio', name: 'Assistant', enabled: true }],
  }))
  const wrapper = mountPanel()
  await flushPromises()
  expect(wrapper.get('[data-reminder="assistant-r1"]').text()).toContain('Assistant')
  expect(wrapper.get('option[value="studio"]').text()).toBe('Assistant')
  await wrapper.get('[data-filter="device"]').setValue('studio')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1].device_id).toBe('studio')
  await wrapper.get('[data-action="edit"]').trigger('click')
  expect(wrapper.getComponent({ name: 'AgentReminderEditor' }).props('reminder').device_id).toBe('studio')
})

it('applies an inclusive local date range without asking for RFC3339 input', async () => {
  const wrapper = mountPanel()
  await flushPromises()
  await wrapper.get('[data-filter="from"]').setValue('2030-01-01')
  await wrapper.get('[data-filter="to"]').setValue('2030-01-03')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1]).toMatchObject({ due_from_ms: new Date('2030-01-01T00:00:00').getTime(), due_to_ms: new Date('2030-01-03T23:59:59.999').getTime() })
  const calls = api.listAgent.mock.calls.length
  await wrapper.get('[data-filter="from"]').setValue('2030-01-04')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.listAgent).toHaveBeenCalledTimes(calls)
  expect(wrapper.get('[role="alert"]').text()).toContain('date range')
})

it('returns to the previous page when deleting its last pending item', async () => {
  api.listAgent.mockResolvedValueOnce(fixture({ total: 51, has_more: true }))
  const wrapper = mountPanel()
  await flushPromises()
  api.listAgent.mockResolvedValueOnce(fixture({ total: 51, page: 2 }))
  await wrapper.findAll('button').find(button => button.text() === 'Next')!.trigger('click')
  await flushPromises()
  api.cancel.mockResolvedValueOnce({ ...reminder, status: 'cancelled' })
  api.listAgent.mockResolvedValueOnce(fixture({ items: [], total: 50, page: 2 })).mockResolvedValueOnce(fixture({ total: 50 }))
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1].page).toBe(1)
  expect(wrapper.find('[data-reminder="r1"]').exists()).toBe(true)
})
