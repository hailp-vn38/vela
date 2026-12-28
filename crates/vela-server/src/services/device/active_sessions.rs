use crate::{
    protocol::ClientFeatures,
    session::{DirectSpeechError, DirectSpeechRequest, SessionEvent, validate_direct_speech},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct ActiveDeviceSession {
    pub session_id: String,
    pub features: ClientFeatures,
    pub sender: mpsc::Sender<SessionEvent>,
    pub close: CancellationToken,
    pub in_flight_reminder: Option<String>,
    snapshots: HashMap<String, ReminderSnapshot>,
}

#[derive(Clone, Debug)]
pub struct ReminderSnapshot {
    pub revision: i64,
    pub item_ids: Vec<String>,
}

pub struct ActiveDeviceSessions {
    entries: Mutex<HashMap<i64, ActiveDeviceSession>>,
    last_speech: Mutex<HashMap<i64, Instant>>,
    scheduler_wakeup: Arc<Notify>,
}

impl Default for ActiveDeviceSessions {
    fn default() -> Self {
        Self::with_wakeup(Arc::new(Notify::new()))
    }
}

impl ActiveDeviceSessions {
    pub fn with_wakeup(scheduler_wakeup: Arc<Notify>) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            last_speech: Mutex::new(HashMap::new()),
            scheduler_wakeup,
        }
    }

    pub fn scheduler_wakeup(&self) -> &Arc<Notify> {
        &self.scheduler_wakeup
    }

    /// Runs an Admin or client speech admission under the same per-Device cooldown.
    ///
    /// Lock order is `entries` then `last_speech`: `speak` holds `entries` when it calls this, so
    /// `admit` must never take `entries`, or the client path would deadlock against it.
    pub fn admit_rate_limited_speech(
        &self,
        device: i64,
        admit: impl FnOnce() -> Result<(), DirectSpeechError>,
    ) -> Result<(), DirectSpeechError> {
        let mut last_speech = self.last_speech.lock().unwrap();
        last_speech.retain(|_, last| last.elapsed() < Duration::from_secs(1));
        if last_speech
            .get(&device)
            .is_some_and(|last| last.elapsed() < Duration::from_secs(1))
        {
            return Err(DirectSpeechError::RateLimited);
        }
        admit()?;
        last_speech.insert(device, Instant::now());
        Ok(())
    }

    pub fn register(
        &self,
        device: i64,
        session_id: String,
        features: ClientFeatures,
        sender: mpsc::Sender<SessionEvent>,
        close: CancellationToken,
    ) {
        let notify_scheduler = features.reminders;
        {
            let mut entries = self.entries.lock().unwrap();
            if let Some(old) = entries.get(&device) {
                old.close.cancel();
            }
            entries.insert(
                device,
                ActiveDeviceSession {
                    session_id,
                    features,
                    sender,
                    close,
                    in_flight_reminder: None,
                    snapshots: HashMap::new(),
                },
            );
        }
        if notify_scheduler {
            self.scheduler_wakeup.notify_one();
        }
    }

    pub fn unregister(&self, device: i64, session_id: &str) -> bool {
        let mut entries = self.entries.lock().unwrap();
        if entries
            .get(&device)
            .is_some_and(|s| s.session_id == session_id)
        {
            entries.remove(&device);
            true
        } else {
            false
        }
    }

    pub fn current(&self, device: i64) -> Option<ActiveDeviceSession> {
        self.entries
            .lock()
            .unwrap()
            .get(&device)
            .filter(|s| !s.close.is_cancelled() && !s.sender.is_closed())
            .cloned()
    }

    pub fn active_device_ids(&self) -> Vec<i64> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| !s.close.is_cancelled() && !s.sender.is_closed())
            .map(|(id, _)| *id)
            .collect()
    }

    pub fn active_reminder_device_ids(&self) -> Vec<i64> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| {
                !s.close.is_cancelled() && !s.sender.is_closed() && s.features.reminders
            })
            .map(|(id, _)| *id)
            .collect()
    }

    pub fn ready_reminder_devices(&self) -> Vec<(i64, String)> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| {
                !s.close.is_cancelled()
                    && !s.sender.is_closed()
                    && s.features.reminders
                    && s.in_flight_reminder.is_none()
            })
            .map(|(id, s)| (*id, s.session_id.clone()))
            .collect()
    }

    pub fn set_in_flight_reminder(
        &self,
        device: i64,
        session_id: &str,
        attempt_id: String,
    ) -> bool {
        let mut entries = self.entries.lock().unwrap();
        let Some(session) = entries.get_mut(&device).filter(|s| {
            !s.close.is_cancelled()
                && !s.sender.is_closed()
                && s.session_id == session_id
                && s.features.reminders
        }) else {
            return false;
        };
        session.in_flight_reminder = Some(attempt_id);
        true
    }

    /// Clears the marker only for the attempt that ended: a late acknowledgement must not release
    /// the attempt that replaced it.
    pub fn clear_in_flight_reminder(&self, device: i64, session_id: &str, attempt_id: &str) {
        let mut cleared = false;
        {
            let mut entries = self.entries.lock().unwrap();
            if let Some(session) = entries
                .get_mut(&device)
                .filter(|s| s.session_id == session_id)
                && session.in_flight_reminder.as_deref() == Some(attempt_id)
                && session.in_flight_reminder.take().is_some()
            {
                cleared = true;
            }
        }
        if cleared {
            self.scheduler_wakeup.notify_one();
        }
    }

    /// Lets a session take reminders again after its acknowledgement never arrived.
    pub fn release_timed_out_reminders(&self, attempt_ids: &[String]) {
        for session in self.entries.lock().unwrap().values_mut() {
            if session
                .in_flight_reminder
                .as_ref()
                .is_some_and(|attempt| attempt_ids.contains(attempt))
            {
                session.in_flight_reminder = None;
            }
        }
    }

    /// Best effort after a committed mutation. Reconnect always requests a complete snapshot.
    pub fn sync_required(&self, device: i64, revision: i64) {
        let Some(session) = self.current(device) else {
            return;
        };
        if !session.features.reminders {
            return;
        }
        let text = serde_json::json!({"type":"reminder","event":"sync_required","session_id":session.session_id,"revision":revision}).to_string();
        let _ = session
            .sender
            .try_send(SessionEvent::ReminderControl { text });
    }

    pub fn remember_snapshot(
        &self,
        device: i64,
        session_id: &str,
        snapshot_id: String,
        revision: i64,
        item_ids: Vec<String>,
    ) -> bool {
        let mut entries = self.entries.lock().unwrap();
        let Some(session) = entries
            .get_mut(&device)
            .filter(|s| s.session_id == session_id && s.features.reminders)
        else {
            return false;
        };
        if session.snapshots.len() >= 4 {
            session.snapshots.clear();
        }
        session
            .snapshots
            .insert(snapshot_id, ReminderSnapshot { revision, item_ids });
        true
    }

    pub fn acknowledge_snapshot(
        &self,
        device: i64,
        session_id: &str,
        snapshot_id: &str,
        revision: i64,
    ) -> Option<ReminderSnapshot> {
        let mut entries = self.entries.lock().unwrap();
        let session = entries
            .get_mut(&device)
            .filter(|s| s.session_id == session_id && s.features.reminders)?;
        let snapshot = session.snapshots.remove(snapshot_id)?;
        (snapshot.revision == revision).then_some(snapshot)
    }

    pub async fn speak(
        &self,
        device: i64,
        request: DirectSpeechRequest,
    ) -> Result<(), DirectSpeechError> {
        validate_direct_speech(&request)?;
        let (reply, received) = oneshot::channel();
        let session_id;
        {
            let mut entries = self.entries.lock().unwrap();
            let session = entries
                .get_mut(&device)
                .filter(|s| !s.close.is_cancelled() && !s.sender.is_closed())
                .ok_or(DirectSpeechError::DeviceOffline)?;
            session_id = session.session_id.clone();
            let is_reminder = matches!(
                request.origin,
                crate::session::SpeechOrigin::Reminder { .. }
            );
            let sender = &session.sender;
            let send = || {
                sender
                    .try_send(SessionEvent::DirectSpeech { request, reply })
                    .map_err(|err| match err {
                        mpsc::error::TrySendError::Full(_) => DirectSpeechError::CapacityReached,
                        mpsc::error::TrySendError::Closed(_) => DirectSpeechError::DeviceOffline,
                    })
            };
            if is_reminder {
                if !session.features.reminders {
                    return Err(DirectSpeechError::UnsupportedFeature);
                }
                send()?;
            } else {
                if !session.features.direct_tts {
                    return Err(DirectSpeechError::UnsupportedFeature);
                }
                self.admit_rate_limited_speech(device, send)?;
            }
        }
        tokio::time::timeout(Duration::from_secs(2), received)
            .await
            .map_err(|_| DirectSpeechError::CapacityReached)?
            .map_err(|_| DirectSpeechError::DeviceOffline)??;
        if self
            .current(device)
            .is_none_or(|s| s.session_id != session_id)
        {
            return Err(DirectSpeechError::InvalidSession);
        }
        Ok(())
    }
}
