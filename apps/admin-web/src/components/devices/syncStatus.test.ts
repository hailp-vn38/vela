import { expect, it } from 'vitest'
import { syncLabelKey } from './syncStatus'
import { translate } from '@/composables/useI18n'

it('distinguishes device sync from confirmed playback and unsupported devices', () => {
  expect(translate(syncLabelKey('acked'))).toBe('Schedule synced to device; playback not yet confirmed')
  expect(translate(syncLabelKey('unsupported'))).toContain('does not support')
  expect(translate(syncLabelKey('out_of_window'))).toContain('waiting for a place')
  expect(translate(syncLabelKey('wake_on_due'))).toContain('woken when due')
  expect(syncLabelKey('unknown')).toBe(syncLabelKey(undefined))
})
