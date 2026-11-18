use super::*;

struct IdleRuntime;

impl Supervised for IdleRuntime {
    fn attach_supervisor(&self, _: &Arc<SupervisorWaker>) {}

    fn supervise_pending(&self) {}

    fn next_timeout_deadline(&self) -> Option<Instant> {
        None
    }
}

#[test]
fn observed_runtime_is_deduplicated_and_dropped_weak_entries_are_pruned() {
    let observed = Mutex::new(Vec::<Weak<dyn Supervised>>::new());
    let runtime = Arc::new(IdleRuntime);
    let runtime_as_supervised: Arc<dyn Supervised> = runtime.clone();

    observe(&observed, &runtime_as_supervised);
    observe(&observed, &runtime_as_supervised);
    assert_eq!(observed.lock().unwrap().len(), 1);

    drop(runtime_as_supervised);
    drop(runtime);
    assert!(live(&observed).is_empty());
    assert!(observed.lock().unwrap().is_empty());
}
