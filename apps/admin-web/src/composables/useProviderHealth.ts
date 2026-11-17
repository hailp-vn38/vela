import { computed, onMounted, ref, type ComputedRef } from 'vue'

import { providersApi } from '@/api/providers'
import type { HealthEntry, ProviderHealthSnapshot } from '@/api/types/providers'
import { useSystemLive } from '@/composables/useSystemLive'

/** Shared view of provider health, preferring the System Live snapshot when present. */
export function useProviderHealth(): {
  snapshot: Readonly<ComputedRef<ProviderHealthSnapshot | null>>
  healthOf: (key: string) => HealthEntry | null
  isSelectable: (key: string) => boolean
  checkNow: (key: string) => Promise<HealthEntry>
} {
  const { snapshot: liveSnapshot } = useSystemLive()
  const restSnapshot = ref<ProviderHealthSnapshot | null>(null)
  const checkedEntries = ref<Record<string, HealthEntry>>({})

  const snapshot = computed(() => {
    const current = liveSnapshot.value?.provider_health ?? restSnapshot.value
    if (!current) return null
    return {
      ...current,
      entries: { ...current.entries, ...checkedEntries.value },
    }
  })

  onMounted(() => {
    if (liveSnapshot.value?.provider_health) return
    void providersApi.health()
      .then((health) => {
        // A live snapshot may arrive while the fallback request is in flight.
        if (!liveSnapshot.value?.provider_health) restSnapshot.value = health
      })
      .catch(() => {
        // The picker remains usable as Unknown when the additive health route is unavailable.
      })
  })

  function healthOf(key: string) {
    return snapshot.value?.entries[key] ?? null
  }

  function isSelectable(key: string) {
    const health = healthOf(key)
    return health?.status !== 'down' && health?.reason !== 'disabled'
  }

  async function checkNow(key: string) {
    const result = await providersApi.checkHealth(key)
    checkedEntries.value = { ...checkedEntries.value, [key]: result }
    if (!liveSnapshot.value?.provider_health) {
      const current = restSnapshot.value
      restSnapshot.value = {
        generated_at: current?.generated_at ?? Date.now(),
        entries: { ...current?.entries, [key]: result },
      }
    }
    return result
  }

  return { snapshot, healthOf, isSelectable, checkNow }
}
