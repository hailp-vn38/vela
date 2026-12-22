import type { AgentTemplate, ProviderInstance, ProviderType } from '@/domain/admin'

const stageTypes = ['vad', 'asr', 'llm', 'tts'] as const satisfies readonly ProviderType[]

export interface PipelineStage {
  type: (typeof stageTypes)[number]
  total: number
  ready: number
  /** The provider most templates use here; a ready one wins, then one that is failing. */
  lead: ProviderInstance | null
}

export function pipelineStages(providers: readonly ProviderInstance[], templates: readonly AgentTemplate[]): PipelineStage[] {
  return stageTypes.map((type) => {
    const candidates = providers.filter(provider => provider.type === type)
    const ready = candidates.filter(provider => provider.status === 'ready')
    const uses = (provider: ProviderInstance) =>
      templates.filter(template => template.providerBindings[type] === provider.id).length
    const failing = candidates.filter(provider => provider.status === 'error')
    const pool = [ready, failing, candidates].find(group => group.length) ?? []
    const [lead = null] = [...pool].sort((a, b) => uses(b) - uses(a))
    return { type, total: candidates.length, ready: ready.length, lead }
  })
}
