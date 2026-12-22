import { computed, type Ref } from 'vue'

import { useI18n } from '@/composables/useI18n'
import { useSystemLive } from '@/composables/useSystemLive'
import { useAdminStore } from '@/stores/admin'
import type { PipelineStage } from './pipeline'

export interface AttentionItem {
  id: string
  tone: 'bad' | 'warn' | 'info'
  text: string
  to: string
}

/** Everything on the Overview that someone should act on, most serious first. */
export function useAttention(stages: Ref<PipelineStage[]>, catalogKnown: Ref<boolean>) {
  const { t } = useI18n()
  const admin = useAdminStore()
  const { snapshot, connection, freshness } = useSystemLive()

  return computed<AttentionItem[]>(() => {
    const items: AttentionItem[] = []
    const add = (tone: AttentionItem['tone'], id: string, text: string, to: string) => items.push({ id, tone, text, to })
    const status = snapshot.value?.status.summary
    const broken = catalogKnown.value ? admin.providers.filter(provider => provider.status === 'error') : []

    if (status && status.status !== 'ready') add('bad', 'readiness', t('overview.attention.readiness'), '/system')
    if (status?.database.enabled && status.database.status !== 'ready') add('bad', 'database', t('system.issue.database'), '/system/logs')
    for (const provider of broken) {
      add('bad', `provider-${provider.id}`, t('overview.attention.providerError', { name: provider.name }), `/providers/${encodeURIComponent(provider.id)}`)
    }
    const failed = status?.providers.failed ?? 0
    if (failed > broken.length) add('bad', 'failed', t('overview.attention.providersFailed', { count: failed }), '/system/runtime')

    if (!status) {
      if (connection.value === 'live' || connection.value === 'reconnecting') add('warn', 'no-status', t('system.issue.noStatus'), '/system/transport')
    } else if (freshness.value.status !== 'fresh' && connection.value !== 'paused') {
      add('warn', 'stale-status', t('system.issue.staleStatus'), '/system/transport')
    }
    const stale = status?.providers.stale ?? 0
    if (stale > 0) add('warn', 'stale', t('overview.attention.providersStale', { count: stale }), '/system/runtime')

    if (!catalogKnown.value) return items
    for (const stage of stages.value) {
      // A broken provider is already listed; one cause is one item.
      if (!stage.ready && stage.lead?.status !== 'error') add('warn', `stage-${stage.type}`, t('overview.attention.stageMissing', { stage: stage.type.toUpperCase() }), '/providers')
    }
    for (const agent of admin.agents) {
      if (!admin.devicesForAgent(agent.id).length) {
        add('info', `agent-${agent.id}`, t('overview.attention.agentNoDevice', { name: agent.name }), `/agents/${encodeURIComponent(agent.id)}`)
      }
    }
    return items
  })
}
