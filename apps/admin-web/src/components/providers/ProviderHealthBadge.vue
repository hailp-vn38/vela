<script setup lang="ts">
import { computed } from 'vue'

import type { HealthEntry, HealthReason, HealthStatus } from '@/api/types/providers'
import { useI18n } from '@/composables/useI18n'
import type { MessageKey } from '@/i18n/messages'

const props = defineProps<{ health?: HealthEntry | null }>()
const { t, formatRelative, formatDateTime } = useI18n()

const status = computed<HealthStatus>(() => props.health?.status ?? 'unknown')
const statusClass = computed(() => {
  switch (status.value) {
    case 'up': return 'border-emerald-500/30 bg-emerald-500/10 text-emerald-500'
    case 'degraded': return 'border-amber-500/30 bg-amber-500/10 text-amber-500'
    case 'down': return 'border-danger/30 bg-danger/10 text-danger'
    case 'unknown': return 'border-border/70 bg-muted/40 text-muted-foreground'
  }
})
const dotClass = computed(() => {
  switch (status.value) {
    case 'up': return 'bg-emerald-500'
    case 'degraded': return 'bg-amber-500'
    case 'down': return 'bg-danger'
    case 'unknown': return 'bg-muted-foreground'
  }
})

const reasonKeys: Record<HealthReason, MessageKey> = {
  ok: 'providerHealth.reason.ok',
  disabled: 'providerHealth.reason.disabled',
  unauthorized: 'providerHealth.reason.unauthorized',
  rate_limited: 'providerHealth.reason.rateLimited',
  unreachable: 'providerHealth.reason.unreachable',
  timeout: 'providerHealth.reason.timeout',
  upstream_error: 'providerHealth.reason.upstreamError',
  runtime_failed: 'providerHealth.reason.runtimeFailed',
  runtime_not_loaded: 'providerHealth.reason.runtimeNotLoaded',
  probe_unsupported: 'providerHealth.reason.probeUnsupported',
}
const statusKeys: Record<HealthStatus, MessageKey> = {
  up: 'providerHealth.status.up',
  degraded: 'providerHealth.status.degraded',
  down: 'providerHealth.status.down',
  unknown: 'providerHealth.status.unknown',
}
const statusLabel = computed(() => t(statusKeys[status.value]))

const tooltip = computed(() => {
  const health = props.health
  const reason = reasonKeys[(health?.reason ?? 'probe_unsupported') as HealthReason]
  const checkedAt = health?.checked_at == null ? null : new Date(health.checked_at)
  const checked = checkedAt && !Number.isNaN(checkedAt.getTime())
    ? `${t('providerHealth.checked')}: ${formatRelative(checkedAt.toISOString())} (${formatDateTime(checkedAt)})`
    : t('providerHealth.notChecked')
  const latency = health?.latency_ms == null
    ? ''
    : `${t('providerHealth.latency')}: ${health.latency_ms} ms`
  return [t(reason), checked, latency, health?.detail ?? ''].filter(Boolean).join('\n')
})
</script>

<template>
  <span
    class="inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium"
    :class="statusClass"
    :title="tooltip"
    :aria-label="`${t('providerHealth.statusLabel')}: ${statusLabel}`"
    data-provider-health-badge
    :data-health-status="status"
  >
    <span class="size-1.5 rounded-full" :class="dotClass" aria-hidden="true" />
    {{ statusLabel }}
  </span>
</template>
