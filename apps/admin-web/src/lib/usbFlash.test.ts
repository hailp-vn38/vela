import { expect, it } from 'vitest'

import { flashSegments } from './usbFlash'

function image(partitions: [type: number, subtype: number, offset: number, size: number][]) {
  const bytes = new Uint8Array(0x20000)
  const view = new DataView(bytes.buffer)
  partitions.forEach(([type, subtype, offset, size], index) => {
    const entry = 0x8000 + index * 32
    view.setUint16(entry, 0x50aa, true)
    bytes[entry + 2] = type
    bytes[entry + 3] = subtype
    view.setUint32(entry + 4, offset, true)
    view.setUint32(entry + 8, size, true)
  })
  return bytes
}

it('leaves the settings partition alone unless asked to erase it', () => {
  const bytes = image([[1, 0, 0xd000, 0x2000], [1, 2, 0x9000, 0x4000]])
  expect(flashSegments(bytes, true).map(({ address, data }) => [address, address + data.length])).toEqual([[0, 0x9000], [0xd000, 0x20000]])
  expect(flashSegments(bytes, false).map(({ address, data }) => [address, data.length])).toEqual([[0, 0x20000]])
})

it('refuses to guess where the settings are', () => {
  expect(() => flashSegments(image([[0, 16, 0x10000, 0x1000]]), true)).toThrow('no_settings_region')
})
