import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { ApiError } from '@/api/errors'
import type { Reminder } from '@/api/reminders'
import AgentReminderEditor from './AgentReminderEditor.vue'

const api = vi.hoisted(() => ({ listAgent: vi.fn(), create: vi.fn(), update: vi.fn() }))
vi.mock('@/api/reminders', () => ({ remindersApi: api }))
const devices = [{ device_id: 'kitchen', name: 'Kitchen', enabled: true }, { device_id: 'bedroom', name: 'Bedroom', enabled: true }, { device_id: 'disabled', name: 'Disabled speaker', enabled: false }]
const reminder: Reminder = { id: 'r1', device_id: 'kitchen', message: 'Take a break', due_at_ms: Date.parse('2030-01-02T08:00:37.123Z'), timezone: 'Asia/Ho_Chi_Minh', row_revision: 7, schedule_revision: 9, sync_status: 'acked', status: 'pending' }
const wrappers: VueWrapper[] = []
function mountEditor(item?: Reminder, initialDevice = '') {
  const wrapper = mount(AgentReminderEditor, { props: { modelValue: true, agentId: 'agent', initialDevice, knownDevices: devices, reminder: item }, global: { stubs: { teleport: true } } })
  wrappers.push(wrapper)
  return wrapper
}
beforeEach(() => {
  vi.resetAllMocks()
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2029-12-01T00:00:00Z'))
  api.listAgent.mockResolvedValue({ devices, device_has_more: false })
  api.create.mockResolvedValue({ id: 'created' })
  api.update.mockResolvedValue(reminder)
})
afterEach(() => { wrappers.splice(0).forEach(wrapper => wrapper.unmount()); vi.useRealTimers() })

it('creates a reminder directly on a chosen device using minute presets and agent scope', async () => {
  const wrapper = mountEditor()
  await flushPromises()
  expect(wrapper.get('[data-action="save"]').attributes('disabled')).toBeDefined()
  await wrapper.get('[data-field="device"]').setValue('bedroom')
  await wrapper.get('[data-field="message"]').setValue('  Check the oven  ')
  await wrapper.get('[data-minutes="5"]').trigger('click')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.create.mock.calls[0]).toEqual(['bedroom', { message: 'Check the oven', delay_seconds: 300, timezone: Intl.DateTimeFormat().resolvedOptions().timeZone }, expect.any(String), 'agent'])
  expect(wrapper.emitted('saved')?.[0]).toEqual(['bedroom'])
  expect(wrapper.emitted('update:modelValue')?.at(-1)).toEqual([false])
})

it('preserves exact time and timezone on a text-only edit and sends the observed row revision', async () => {
  const wrapper = mountEditor(reminder)
  await flushPromises()
  expect(api.listAgent).not.toHaveBeenCalled()
  expect(wrapper.find('[data-field="device"]').exists()).toBe(false)
  expect(wrapper.text()).toContain('Kitchen')
  await wrapper.get('[data-field="message"]').setValue('Take a longer break')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.update.mock.calls[0]).toEqual(['kitchen', 'r1', 7, { message: 'Take a longer break' }, expect.any(String), 'agent'])
})

it('converts a local date and time to an explicit UTC instant when rescheduling', async () => {
  const wrapper = mountEditor(reminder)
  await wrapper.get('[data-field="at"]').setValue('2030-02-03T14:15')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.update.mock.calls[0]?.[3]).toEqual({ message: reminder.message, scheduled_at: new Date('2030-02-03T14:15').toISOString(), timezone: Intl.DateTimeFormat().resolvedOptions().timeZone })
})

it('keeps idempotency identity on retry and changes it when the target changes', async () => {
  api.create.mockRejectedValue(new Error('offline'))
  const wrapper = mountEditor(undefined, 'kitchen')
  await flushPromises()
  await wrapper.get('[data-field="message"]').setValue('Retry me')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('offline')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.create.mock.calls[0]?.[2]).toBe(api.create.mock.calls[1]?.[2])
  await wrapper.get('[data-field="device"]').setValue('bedroom')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(api.create.mock.calls[2]?.[2]).not.toBe(api.create.mock.calls[1]?.[2])
})

it('keeps the draft visible and blocks stale writes after a revision conflict', async () => {
  api.update.mockRejectedValue(new ApiError('conflict', 409, 'revision_conflict'))
  const wrapper = mountEditor(reminder)
  await wrapper.get('[data-field="message"]').setValue('My draft')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(wrapper.get('[role="alert"]').text()).toContain('changed elsewhere')
  expect((wrapper.get('textarea').element as HTMLTextAreaElement).value).toBe('My draft')
  expect(wrapper.emitted('conflict')).toHaveLength(1)
  expect(wrapper.get('[data-action="save"]').attributes('disabled')).toBeDefined()
  await wrapper.get('form').trigger('submit')
  expect(api.update).toHaveBeenCalledTimes(1)
  expect(wrapper.emitted('saved')).toBeUndefined()
})

it('loads later devices without losing the selected target and disables unavailable devices', async () => {
  api.listAgent.mockResolvedValueOnce({ devices, device_has_more: true }).mockResolvedValueOnce({ devices: [{ device_id: 'office', name: 'Office', enabled: true }], device_has_more: false })
  const wrapper = mountEditor(undefined, 'bedroom')
  await flushPromises()
  expect(wrapper.get('option[value="disabled"]').attributes('disabled')).toBeDefined()
  await wrapper.get('[data-action="more-devices"]').trigger('click')
  await flushPromises()
  expect(api.listAgent.mock.calls.at(-1)?.[1].device_page).toBe(2)
  expect((wrapper.get('[data-field="device"]').element as HTMLSelectElement).value).toBe('bedroom')
  expect(wrapper.get('option[value="office"]').text()).toBe('Office')
})

it('does not submit empty messages, disabled targets, invalid durations or past dates', async () => {
  const wrapper = mountEditor(undefined, 'disabled')
  await flushPromises()
  await wrapper.get('[data-field="message"]').setValue('Hello')
  await wrapper.get('form').trigger('submit')
  expect(api.create).not.toHaveBeenCalled()
  await wrapper.get('[data-field="device"]').setValue('kitchen')
  await wrapper.get('[data-field="duration"]').setValue(0)
  await wrapper.get('form').trigger('submit')
  expect(api.create).not.toHaveBeenCalled()
  await wrapper.get('[data-mode="absolute"]').trigger('click')
  await wrapper.get('[data-field="at"]').setValue('2020-01-01T08:00')
  await wrapper.get('form').trigger('submit')
  expect(api.create).not.toHaveBeenCalled()
  await wrapper.get('[data-field="at"]').setValue('2030-01-01T08:00')
  await wrapper.get('[data-field="message"]').setValue('Bad\nmessage')
  await wrapper.get('form').trigger('submit')
  expect(api.create).not.toHaveBeenCalled()
})
