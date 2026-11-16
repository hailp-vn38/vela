import { mount, flushPromises, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ApiError } from '@/api/errors'
import type { ReminderPage } from '@/api/reminders'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import DeviceReminders from './DeviceReminders.vue'

const api = vi.hoisted(() => ({ list: vi.fn(), listAgent: vi.fn(), create: vi.fn(), update: vi.fn(), cancel: vi.fn() }))
vi.mock('@/api/reminders', () => ({ remindersApi: api }))
const item = { id: 'r1', device_id: 'physical', message: 'Check the washer', due_at_ms: Date.parse('2030-01-02T08:00:37.123Z'), timezone: 'UTC', status: 'pending', row_revision: 4, schedule_revision: 6, sync_status: 'acked' }
function fixture(overrides: Partial<ReminderPage> = {}): ReminderPage {
  return { items: [item], total: 1, page: 1, page_size: 50, has_more: false, schedule_summary: { schedule_revision: 6, last_acked_revision: 6, session_connected: null, reminder_capable: null }, ...overrides }
}
const wrappers: VueWrapper[] = []
function panel(props: Partial<InstanceType<typeof DeviceReminders>['$props']> = {}) {
  const wrapper = mount(DeviceReminders, { props: { deviceId: 'physical', deviceName: 'Kitchen', ...props }, global: { stubs: { teleport: true } } })
  wrappers.push(wrapper)
  return wrapper
}
beforeEach(() => { vi.resetAllMocks(); api.list.mockResolvedValue(fixture()); api.create.mockResolvedValue({ id: 'new' }); api.update.mockResolvedValue(item); api.cancel.mockResolvedValue({ ...item, status: 'cancelled' }) })
afterEach(() => wrappers.splice(0).forEach(wrapper => wrapper.unmount()))

it('shows a compact agenda with direct actions and opens a device-bound quick editor', async () => {
  const wrapper = panel()
  await flushPromises()
  expect(wrapper.text()).toContain('Kitchen')
  expect(wrapper.find('textarea').exists()).toBe(false)
  expect(wrapper.get('[data-reminder="r1"]').text()).toContain('Check the washer')
  expect(wrapper.text()).toContain('Schedule synced to device')
  expect(wrapper.text()).not.toContain('Online')
  await wrapper.get('[data-action="create"]').trigger('click')
  expect(wrapper.get('[role="dialog"]').text()).toContain('Kitchen')
  expect(wrapper.find('[data-field="device"]').exists()).toBe(false)
  expect(wrapper.find('input[placeholder*="2026-"]').exists()).toBe(false)
  await wrapper.get('textarea').setValue('Drink water')
  await wrapper.get('[data-minutes="5"]').trigger('click')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.create.mock.calls[0]).toEqual(['physical', { message: 'Drink water', delay_seconds: 300, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone }, expect.any(String), undefined])
  expect(api.listAgent).not.toHaveBeenCalled()
  expect(wrapper.emitted('changed')).toHaveLength(1)
})

it('preserves the scoped create endpoint and mutation identity when retrying', async () => {
  api.create.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ id: 'new' })
  const wrapper = panel({ agentId: 'current' })
  await flushPromises()
  await wrapper.get('[data-action="create"]').trigger('click')
  await wrapper.get('textarea').setValue('Scoped')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.create.mock.calls[0]?.[2]).toBe(api.create.mock.calls[1]?.[2])
  expect(api.create.mock.calls[1]?.[3]).toBe('current')
  expect(wrapper.text()).toContain('Saved')
})

it('edits with the observed revision while preserving the exact scheduled instant', async () => {
  const wrapper = panel()
  await flushPromises()
  await wrapper.get('[data-action="edit"]').trigger('click')
  await wrapper.get('textarea').setValue('Updated')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.update.mock.calls[0]).toEqual(['physical', 'r1', 4, { message: 'Updated' }, expect.any(String), undefined])
})

it('keeps the edit draft on conflict and refreshes the list', async () => {
  api.update.mockRejectedValueOnce(new ApiError('conflict', 409, 'revision_conflict'))
  const wrapper = panel()
  await flushPromises()
  await wrapper.get('[data-action="edit"]').trigger('click')
  await wrapper.get('textarea').setValue('My draft')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('changed elsewhere')
  expect((wrapper.get('textarea').element as HTMLTextAreaElement).value).toBe('My draft')
  expect(wrapper.get('[data-action="save"]').attributes('disabled')).toBeDefined()
  expect(api.list).toHaveBeenCalledTimes(2)
  expect(wrapper.emitted('changed')).toBeUndefined()
})

it('confirms deletion and keeps its idempotency key on retry', async () => {
  api.cancel.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ status: 'cancelled' })
  const wrapper = panel()
  await flushPromises()
  await wrapper.get('[data-action="delete"]').trigger('click')
  expect(api.cancel).not.toHaveBeenCalled()
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('offline')
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(api.cancel.mock.calls[0]?.slice(0, 3)).toEqual(['physical', 'r1', 4])
  expect(api.cancel.mock.calls[0]?.[3]).toBe(api.cancel.mock.calls[1]?.[3])
})

it('switches history filters without showing pending actions for terminal reminders', async () => {
  const wrapper = panel()
  await flushPromises()
  api.list.mockResolvedValueOnce(fixture({ items: [{ ...item, status: 'completed' }] }))
  await wrapper.get('[data-status="completed"]').trigger('click')
  await flushPromises()
  expect(api.list.mock.calls.at(-1)?.slice(0, 3)).toEqual(['physical', 'completed', 1])
  expect(wrapper.find('[data-action="edit"]').exists()).toBe(false)
  expect(wrapper.find('[data-action="delete"]').exists()).toBe(false)
})

it('shows unsupported firmware and loading placeholders without inferring online presence', async () => {
  let resolve!: (value: ReminderPage) => void
  api.list.mockReturnValueOnce(new Promise<ReminderPage>(done => { resolve = done }))
  const wrapper = panel()
  expect(wrapper.get('[role="status"]').text()).toContain('Loading')
  resolve(fixture({ schedule_summary: { schedule_revision: 6, last_acked_revision: 0, session_connected: false, reminder_capable: false } }))
  await flushPromises()
  expect(wrapper.text()).toContain('does not support')
  expect(wrapper.text()).not.toContain('Online')
})

it('ignores an old mutation after switching devices', async () => {
  let resolve!: () => void
  api.cancel.mockReturnValueOnce(new Promise<void>(done => { resolve = done }))
  const wrapper = panel()
  await flushPromises()
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  api.list.mockResolvedValue(fixture({ items: [], total: 0 }))
  await wrapper.setProps({ deviceId: 'other', deviceName: 'Bedroom' })
  await flushPromises()
  resolve()
  await flushPromises()
  expect(wrapper.text()).not.toContain('removed from the pending schedule')
  expect(wrapper.emitted('changed')).toBeUndefined()
  expect(api.list.mock.calls.at(-1)?.[0]).toBe('other')
})

it('returns to the previous page after deleting the last reminder on a page', async () => {
  api.list.mockResolvedValueOnce(fixture({ total: 51, has_more: true }))
  const wrapper = panel()
  await flushPromises()
  api.list.mockResolvedValueOnce(fixture({ page: 2, total: 51 }))
  await wrapper.get('[data-action="next"]').trigger('click')
  await flushPromises()
  api.list.mockResolvedValueOnce(fixture({ page: 2, total: 50, items: [] })).mockResolvedValueOnce(fixture({ total: 50 }))
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(api.list.mock.calls.at(-1)?.[2]).toBe(1)
  expect(wrapper.find('[data-reminder="r1"]').exists()).toBe(true)
})

it('blocks new reminders on a disabled device while retaining its existing agenda', async () => {
  const wrapper = panel({ deviceEnabled: false })
  await flushPromises()
  expect(wrapper.get('[data-action="create"]').attributes('disabled')).toBeDefined()
  expect(wrapper.text()).toContain('Disabled')
  expect(wrapper.find('[data-reminder="r1"]').exists()).toBe(true)
})

it('refreshes on cancellation conflict without reporting a deletion', async () => {
  api.cancel.mockRejectedValueOnce(new ApiError('conflict', 409, 'revision_conflict'))
  const wrapper = panel()
  await flushPromises()
  await wrapper.get('[data-action="delete"]').trigger('click')
  wrapper.getComponent(ConfirmDialog).vm.$emit('confirm')
  await flushPromises()
  expect(api.list).toHaveBeenCalledTimes(2)
  expect(wrapper.get('[role="alert"]').text()).toContain('changed')
  expect(wrapper.text()).not.toContain('removed from the pending schedule')
})
