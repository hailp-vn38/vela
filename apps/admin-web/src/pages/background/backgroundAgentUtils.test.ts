import { describe, expect, it } from 'vitest'

import type { BackgroundAgentConfig, BackgroundProviderOption } from '@/api/types/agent-jobs'

import { providerOptionsForAgent, providerOptionsForTag } from './backgroundAgentUtils'

const providers: BackgroundProviderOption[] = [
  { ref: 'gateway:cc/chat', name: 'Chat', source: 'gateway', tags: ['chat'] },
  { ref: 'gateway:cx/vision', name: 'Vision', source: 'gateway', tags: ['vision'] },
  {
    ref: 'gateway:cc/off',
    name: 'Off',
    source: 'gateway',
    tags: ['chat'],
    disabled: true,
  },
]

const mediaCreator = {
  id: 'media_creator',
  allowed_capability_tags: ['chat', 'image'],
} as BackgroundAgentConfig

describe('providerOptionsForAgent', () => {
  it('lists only options that satisfy the agent tags, disabled ones included', () => {
    const refs = providerOptionsForAgent(providers, mediaCreator).map(option => option.ref)

    expect(refs).toEqual(['gateway:cc/chat', 'gateway:cc/off'])
  })

  it('keeps the selected option that lacks the tags, with the tags it is missing', () => {
    const options = providerOptionsForAgent(providers, mediaCreator, 'gateway:cx/vision')

    const selected = options.find(option => option.ref === 'gateway:cx/vision')
    expect(selected?.missing_tags).toEqual(['chat', 'image'])
    expect(options.find(option => option.ref === 'gateway:cc/chat')?.missing_tags).toBeUndefined()
  })

  it('keeps a selected option that satisfies the tags without a missing list', () => {
    const selected = providerOptionsForAgent(providers, mediaCreator, 'gateway:cc/off').find(
      option => option.ref === 'gateway:cc/off',
    )

    expect(selected?.disabled).toBe(true)
    expect(selected?.missing_tags).toBeUndefined()
  })
})

describe('providerOptionsForTag', () => {
  it('keeps the selected option even when it lacks the tag', () => {
    const options = providerOptionsForTag(providers, 'vision', 'gateway:cc/chat')

    expect(options.map(option => option.ref)).toEqual(['gateway:cc/chat', 'gateway:cx/vision'])
    expect(options.find(option => option.ref === 'gateway:cc/chat')?.missing_tags).toEqual([
      'vision',
    ])
  })

  it('drops unselected options that lack the tag', () => {
    const options = providerOptionsForTag(providers, 'vision')

    expect(options.map(option => option.ref)).toEqual(['gateway:cx/vision'])
  })
})
