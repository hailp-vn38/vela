import { firmwareApi } from '@/api/firmware'
import type { FirmwareRelease } from '@/api/types/firmware'
import { translate } from '@/composables/useI18n'

/** The files the manifest names, with the manifest last: it completes the upload. */
export async function uploadOrder(selected: File[]): Promise<File[]> {
  const manifest = selected.find(file => file.name === 'manifest.json')
  if (!manifest) throw new Error(translate('firmware.noManifest'))
  let names: string[]
  try {
    const parsed = JSON.parse(await manifest.text()) as { artifacts: { file: string }[] }
    names = parsed.artifacts.map(artifact => artifact.file)
  } catch {
    throw new Error(translate('firmware.badManifest'))
  }
  const files = names.map((name) => {
    const file = selected.find(candidate => candidate.name === name)
    if (!file) throw new Error(translate('firmware.missingFile', { file: name }))
    return file
  })
  return [...files, manifest]
}

export async function uploadRelease(
  selected: File[],
  onFile: (file: string, index: number, total: number) => void,
): Promise<FirmwareRelease> {
  const files = await uploadOrder(selected)
  // Works on plain HTTP too, where crypto.randomUUID does not exist.
  const uploadId = Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('')
  let release: FirmwareRelease | undefined
  for (const [index, file] of files.entries()) {
    onFile(file.name, index + 1, files.length)
    release = await firmwareApi.uploadFile(uploadId, file)
  }
  return release!
}
