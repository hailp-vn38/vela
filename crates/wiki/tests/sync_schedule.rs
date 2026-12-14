use std::time::Duration;
use tempfile::TempDir;
use tokio::time::Instant;
use wiki::{Wiki, WikiConfig};

const DEBOUNCE: Duration = Duration::from_millis(100);
const INTERVAL: Duration = Duration::from_secs(3_600);

fn open(dir: &TempDir) -> Wiki {
    Wiki::builder(WikiConfig::new(dir.path())).open().unwrap()
}

#[tokio::test(start_paused = true)]
async fn write_makes_sync_due_after_debounce() {
    let dir = TempDir::new().unwrap();
    let wiki = open(&dir);
    let mut scheduler = wiki.sync().scheduler(DEBOUNCE, INTERVAL);
    let start = Instant::now();
    wiki.files().write("wiki/a.md", "# A\n", None).unwrap();
    scheduler.due().await;
    assert_eq!(start.elapsed(), DEBOUNCE);
}

#[tokio::test(start_paused = true)]
async fn later_write_restarts_debounce() {
    let dir = TempDir::new().unwrap();
    let wiki = open(&dir);
    let mut scheduler = wiki.sync().scheduler(DEBOUNCE, INTERVAL);
    let start = Instant::now();
    wiki.files().write("wiki/a.md", "# A\n", None).unwrap();
    let writer = wiki.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        writer.files().write("wiki/b.md", "# B\n", None).unwrap();
    });
    scheduler.due().await;
    assert_eq!(start.elapsed(), Duration::from_millis(160));
}

#[tokio::test(start_paused = true)]
async fn without_writes_sync_is_due_on_the_interval() {
    let dir = TempDir::new().unwrap();
    let wiki = open(&dir);
    let mut scheduler = wiki.sync().scheduler(DEBOUNCE, INTERVAL);
    let start = Instant::now();
    scheduler.due().await;
    assert_eq!(start.elapsed(), INTERVAL);
    scheduler.synced();
    scheduler.due().await;
    assert_eq!(start.elapsed(), INTERVAL * 2);
}

#[tokio::test(start_paused = true)]
async fn external_changes_do_not_trigger_a_sync() {
    let dir = TempDir::new().unwrap();
    let wiki = open(&dir);
    let mut scheduler = wiki.sync().scheduler(DEBOUNCE, INTERVAL);
    let start = Instant::now();
    std::fs::write(dir.path().join("wiki/x.md"), "# X\n").unwrap();
    assert!(wiki.notice_external(["wiki/x.md"]).unwrap());
    scheduler.due().await;
    assert_eq!(start.elapsed(), INTERVAL);
}
