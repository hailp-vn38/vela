import { computed } from 'vue'
import type { Reminder } from '@/api/reminders'
import { useI18n } from '@/composables/useI18n'

const localDay = (date: Date) => `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`

/** Both reminder screens group the server's paginated results in the browser's timezone. */
export function useReminderAgenda(items: () => readonly Reminder[]) {
  const { locale, t } = useI18n()
  const groups = computed(() => {
    const result: { key: string; label: string; items: Reminder[] }[] = []
    const today = new Date()
    const tomorrow = new Date(today.getFullYear(), today.getMonth(), today.getDate() + 1)
    for (const item of items()) {
      const date = new Date(item.due_at_ms)
      const key = localDay(date)
      let group = result.find(entry => entry.key === key)
      if (!group) {
        const label = key === localDay(today) ? t('reminders.today') : key === localDay(tomorrow) ? t('reminders.tomorrow')
          : date.toLocaleDateString(locale.value === 'vi' ? 'vi-VN' : 'en-US', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
        group = { key, label, items: [] }
        result.push(group)
      }
      group.items.push(item)
    }
    return result
  })
  function clock(ms: number) {
    return new Date(ms).toLocaleTimeString(locale.value === 'vi' ? 'vi-VN' : 'en-GB', { hour: '2-digit', minute: '2-digit' })
  }
  return { groups, clock }
}
