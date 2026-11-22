import { expect, it, vi } from 'vitest'

const requestJson = vi.hoisted(() => vi.fn())
vi.mock('./client', async () => {
  const actual = await vi.importActual<typeof import('./client')>('./client')
  return { ...actual, requestJson }
})

import { inferenceApi } from './inference-api'

it('reads status from the admin inference-api base path', async () => {
  requestJson.mockResolvedValueOnce({ status: { enabled: false } })
  await inferenceApi.status()
  expect(requestJson).toHaveBeenCalledWith('/api/admin/inference-api/status', {}, { signal: undefined })
})

it('lists keys and forwards include_revoked only when requested', async () => {
  requestJson.mockResolvedValueOnce({ keys: [] })
  await inferenceApi.listKeys({ includeRevoked: true })
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/keys?include_revoked=true',
    {},
    { signal: undefined },
  )

  requestJson.mockResolvedValueOnce({ keys: [] })
  await inferenceApi.listKeys()
  expect(requestJson).toHaveBeenLastCalledWith('/api/admin/inference-api/keys', {}, { signal: undefined })
})

it('creates a key with a JSON body and returns the one-time secret response', async () => {
  requestJson.mockResolvedValueOnce({ key: { id: 'k1' }, secret: 'vela-sk-x' })
  await inferenceApi.createKey({ name: 'Cursor' })
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/keys',
    { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ name: 'Cursor' }) },
    { signal: undefined },
  )
})

it('patches a key with the revision as If-Match', async () => {
  requestJson.mockResolvedValueOnce({ key: { id: 'k1' } })
  await inferenceApi.updateKey('k1', { enabled: false }, 3)
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/keys/k1',
    { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ enabled: false }) },
    { revision: 3, signal: undefined },
  )
})

it('revokes a key with DELETE', async () => {
  requestJson.mockResolvedValueOnce(undefined)
  await inferenceApi.revokeKey('k1')
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/keys/k1',
    { method: 'DELETE' },
    { signal: undefined },
  )
})

it('lists models and encodes provider keys in alias routes', async () => {
  requestJson.mockResolvedValueOnce({ models: [] })
  await inferenceApi.listModels()
  expect(requestJson).toHaveBeenLastCalledWith('/api/admin/inference-api/models', {}, { signal: undefined })

  requestJson.mockResolvedValueOnce({ model: { alias: 'smart' } })
  await inferenceApi.setAlias('llm codex/1', 'smart')
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/models/llm%20codex%2F1/alias',
    { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ alias: 'smart' }) },
    { signal: undefined },
  )

  requestJson.mockResolvedValueOnce(undefined)
  await inferenceApi.deleteAlias('llm codex/1')
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/models/llm%20codex%2F1/alias',
    { method: 'DELETE' },
    { signal: undefined },
  )
})

it('requests usage with range, bucket and optional key filter', async () => {
  requestJson.mockResolvedValueOnce({ usage: { totals: {}, series: [], by_key: [], by_model: [] } })
  await inferenceApi.usage({ range: '7d', bucket: 'day', keyId: 'k1' })
  expect(requestJson).toHaveBeenLastCalledWith(
    '/api/admin/inference-api/usage?range=7d&bucket=day&key_id=k1',
    {},
    { signal: undefined },
  )
})
