/** Writes an ESP32 whole-flash image over Web Serial. */
import type { FlashOptions } from 'esptool-js'

type Segment = FlashOptions['fileArray'][number]

const PARTITION_TABLE = 0x8000
const PARTITION_ENTRY = 32
const PARTITION_MAGIC = 0x50aa
const TYPE_DATA = 1
const SUBTYPE_NVS = 2

export class UsbFlashError extends Error {
  constructor(readonly code: 'wrong_chip' | 'flash_too_small' | 'no_settings_region') {
    super(code)
  }
}

/** Browsers offer Web Serial only on Chromium, over HTTPS or on localhost. */
export function usbFlashSupported() {
  return 'serial' in navigator
}

/** The parts of the image to write. Wi-Fi and server settings live in the `nvs` partition, which the image fills with 0xFF. */
export function flashSegments(image: Uint8Array, keepSettings: boolean): Segment[] {
  if (!keepSettings) return [{ data: image, address: 0 }]
  const view = new DataView(image.buffer, image.byteOffset, image.byteLength)
  for (let entry = PARTITION_TABLE; entry + PARTITION_ENTRY <= image.length; entry += PARTITION_ENTRY) {
    if (view.getUint16(entry, true) !== PARTITION_MAGIC) break
    if (image[entry + 2] !== TYPE_DATA || image[entry + 3] !== SUBTYPE_NVS) continue
    const start = view.getUint32(entry + 4, true)
    const end = start + view.getUint32(entry + 8, true)
    return [
      { data: image.subarray(0, start), address: 0 },
      { data: image.subarray(end), address: end },
    ]
  }
  throw new UsbFlashError('no_settings_region')
}

export async function flashOverUsb(
  port: SerialPort,
  image: Uint8Array,
  options: { chipId?: number; keepSettings: boolean; onProgress: (fraction: number) => void },
) {
  const segments = flashSegments(image, options.keepSettings)
  const { ESPLoader, Transport } = await import('esptool-js')
  const transport = new Transport(port)
  try {
    const loader = new ESPLoader({ transport, baudrate: 460800, romBaudrate: 115200 })
    await loader.main()
    // Nothing is written yet, so the board can go back to the firmware it has.
    const refuse = async (code: 'wrong_chip' | 'flash_too_small') => {
      await loader.after('hard_reset').catch(() => undefined)
      throw new UsbFlashError(code)
    }
    if (options.chipId !== undefined && loader.chip.IMAGE_CHIP_ID !== options.chipId) await refuse('wrong_chip')
    const size = await loader.detectFlashSize()
    if (size && loader.flashSizeBytes(size as Parameters<typeof loader.flashSizeBytes>[0]) < image.length) await refuse('flash_too_small')
    const total = segments.reduce((sum, segment) => sum + segment.data.length, 0)
    await loader.writeFlash({
      fileArray: segments,
      flashMode: 'keep',
      flashFreq: 'keep',
      flashSize: 'keep',
      eraseAll: false,
      compress: true,
      reportProgress(index, written, size) {
        const before = segments.slice(0, index).reduce((sum, segment) => sum + segment.data.length, 0)
        options.onProgress((before + segments[index]!.data.length * (written / size)) / total)
      },
    })
    await loader.after('hard_reset')
  } finally {
    await transport.disconnect().catch(() => undefined)
  }
}
