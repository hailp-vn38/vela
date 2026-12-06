//! Event collector and the reference client of the observation contract.
use super::support::*;

// ───────────────────────────── collector ─────────────────────────────

/// Đọc subscription ở task riêng và ghi lại mọi item theo thứ tự nhận.
pub struct Collector {
    pub items: Arc<Mutex<Vec<FeedItem>>>,
}

pub fn collect(mut sub: Subscription) -> Collector {
    let items = Arc::new(Mutex::new(Vec::new()));
    let sink = items.clone();
    tokio::spawn(async move {
        while let Some(item) = sub.recv().await {
            sink.lock().unwrap().push(item);
        }
    });
    Collector { items }
}

impl Collector {
    pub fn events(&self) -> Vec<ExecutionEvent> {
        self.items
            .lock()
            .unwrap()
            .iter()
            .filter_map(|i| match i {
                FeedItem::Event(e) => Some(e.clone()),
                FeedItem::ResyncRequired | FeedItem::Task(_) => None,
            })
            .collect()
    }

    pub fn types(&self) -> Vec<String> {
        self.events().into_iter().map(|e| e.event_type).collect()
    }

    pub fn of(&self, ty: &str) -> Vec<ExecutionEvent> {
        self.events()
            .into_iter()
            .filter(|e| e.event_type == ty)
            .collect()
    }

    pub async fn wait_for(&self, what: &str, pred: impl Fn(&[ExecutionEvent]) -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            if pred(&self.events()) {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timeout waiting for {what}; got {:?}",
                self.types()
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

pub fn position(events: &[ExecutionEvent], pred: impl Fn(&ExecutionEvent) -> bool) -> usize {
    events
        .iter()
        .position(pred)
        .unwrap_or_else(|| panic!("event not found in {:?}", types_of(events)))
}

pub fn types_of(events: &[ExecutionEvent]) -> Vec<&str> {
    events.iter().map(|e| e.event_type.as_str()).collect()
}

pub fn deltas_of(events: &[ExecutionEvent], session: &str) -> String {
    events
        .iter()
        .filter(|e| e.event_type == "text.delta" && e.session_id == session)
        .map(|e| e.payload["delta"].as_str().unwrap().to_owned())
        .collect()
}

// ───────────────────────────── client harness ─────────────────────────────

/// Trạng thái client reference (docs/16 §16.8). Chỉ dựng từ snapshot canonical; event committed
/// chỉ làm invalidate, ephemeral chỉ là preview.
#[derive(Default)]
pub struct View {
    pub snapshot: Option<FamilySnapshot>,
    pub previews: HashMap<String, String>,
    pub subscriptions: usize,
    pub resyncs: usize,
    pub refreshes: usize,
    /// Snapshot có revision của một session thấp hơn snapshot trước đó.
    pub regressions: usize,
    /// Event committed tới với revision thấp hơn revision cao nhất đã thấy của session đó.
    pub inversions: usize,
    pub terminal_events: usize,
}

pub struct Observer {
    pub view: Arc<Mutex<View>>,
}

pub fn is_terminal_event(e: &ExecutionEvent) -> bool {
    matches!(
        e.event_type.as_str(),
        "run.completed" | "run.failed" | "run.cancelled" | "run.interrupted" | "tool.completed"
    )
}

pub fn spawn_observer(o: Arc<Orchestrator>, root: String, refresh: Duration) -> Observer {
    let view = Arc::new(Mutex::new(View::default()));
    let shared = view.clone();
    tokio::spawn(async move {
        let who = alice();
        let apply = |snap: FamilySnapshot| {
            let mut v = shared.lock().unwrap();
            if let Some(old) = &v.snapshot {
                let regressed = old.sessions().any(|s| {
                    snap.session(&s.session_id)
                        .is_some_and(|n| n.state_revision < s.state_revision)
                });
                if regressed {
                    v.regressions += 1;
                }
            }
            // Canonical thắng preview: bỏ preview của session đã hết active.
            v.previews.retain(|session, _| {
                snap.session(session).is_some_and(
                    |s| matches!(&s.latest_run, Some(r) if r.status == RunStatus::Running),
                )
            });
            v.refreshes += 1;
            v.snapshot = Some(snap);
        };
        'connect: loop {
            // Subscribe TRƯỚC snapshot.
            let Ok(mut sub) = o.subscribe(&who, &root).await else {
                return;
            };
            {
                let mut v = shared.lock().unwrap();
                v.subscriptions += 1;
                v.previews.clear();
            }
            let mut seen: HashMap<String, i64> = HashMap::new();
            match o.snapshot(&who, &root).await {
                Ok(s) => apply(s),
                Err(_) => return,
            }
            loop {
                let active = shared
                    .lock()
                    .unwrap()
                    .snapshot
                    .as_ref()
                    .is_some_and(FamilySnapshot::has_active_work);
                let tick = async {
                    if active {
                        tokio::time::sleep(refresh).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                tokio::select! {
                    item = sub.recv() => match item {
                        Some(FeedItem::Event(e)) => {
                            if is_terminal_event(&e) {
                                shared.lock().unwrap().terminal_events += 1;
                            }
                            if let Some(rev) = e.state_revision {
                                let max = seen.entry(e.session_id.clone()).or_insert(0);
                                if rev < *max {
                                    shared.lock().unwrap().inversions += 1;
                                }
                                *max = (*max).max(rev);
                                // Refresh tới khi snapshot không cũ hơn mọi invalidation đã thấy.
                                loop {
                                    let current = shared.lock().unwrap().snapshot.clone();
                                    if current.as_ref().is_some_and(|s| {
                                        seen.iter().all(|(sid, r)| s.covers(sid, *r))
                                    }) {
                                        break;
                                    }
                                    match o.snapshot(&who, &root).await {
                                        Ok(s) => apply(s),
                                        Err(_) => return,
                                    }
                                }
                            } else if e.event_type == "text.delta" {
                                let mut v = shared.lock().unwrap();
                                let active = v.snapshot.as_ref().is_some_and(|s| {
                                    s.session(&e.session_id).is_some_and(|x| {
                                        matches!(&x.latest_run, Some(r) if r.status == RunStatus::Running)
                                    })
                                });
                                if active {
                                    v.previews
                                        .entry(e.session_id.clone())
                                        .or_default()
                                        .push_str(e.payload["delta"].as_str().unwrap_or_default());
                                }
                            }
                        }
                        Some(FeedItem::Task(_)) => {}
                        Some(FeedItem::ResyncRequired) | None => {
                            shared.lock().unwrap().resyncs += 1;
                            continue 'connect;
                        }
                    },
                    () = tick => match o.snapshot(&who, &root).await {
                        Ok(s) => apply(s),
                        Err(_) => return,
                    },
                }
            }
        }
    });
    Observer { view }
}

impl Observer {
    pub async fn eventually(&self, what: &str, within: Duration, pred: impl Fn(&View) -> bool) {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            if pred(&self.view.lock().unwrap()) {
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timeout waiting for {what}"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

pub fn root_completed(v: &View) -> bool {
    v.snapshot
        .as_ref()
        .is_some_and(|s| matches!(&s.root.latest_run, Some(r) if r.status == RunStatus::Completed))
}
