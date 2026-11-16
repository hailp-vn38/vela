/** Label key for a reminder's sync status; unknown or missing values keep the generic awaiting-sync label. */
export function syncLabelKey(syncStatus: string | undefined) {
  switch (syncStatus) {
    case 'acked': return 'reminders.syncAcked'
    case 'unsupported': return 'reminders.unsupported'
    case 'out_of_window': return 'reminders.syncOutOfWindow'
    case 'wake_on_due': return 'reminders.syncWakeOnDue'
    default: return 'reminders.syncPending'
  }
}
