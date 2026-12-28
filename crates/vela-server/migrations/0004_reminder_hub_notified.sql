-- The due time the Notification Hub was last told about. It lives on the reminder, not in the
-- inbox: users delete inbox items, and a rescheduled reminder must notify again.
ALTER TABLE device_reminders ADD COLUMN hub_notified_due_at_ms INTEGER;
UPDATE device_reminders SET hub_notified_due_at_ms = due_at_ms
WHERE EXISTS (
  SELECT 1 FROM notifications_inbox n
  WHERE n.dedup_key = 'device_reminder_due:' || device_reminders.id
);
