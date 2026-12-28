use super::*;

fn backups(root: &Path) -> Backups {
    Backups {
        dir: root.join("backups"),
        databases: [
            (SERVER_FILE, root.join("server/vela.db")),
            ("orchestrator.db", root.join("store/orchestrator.db")),
            ("news.sqlite", root.join("news/news.sqlite")),
        ],
        settings: ["agent_settings.json", "knowledge_mcp_settings.json"]
            .map(|name| (name, root.join("store").join(name))),
    }
}

async fn wal(path: &Path) -> SqliteConnection {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .connect()
        .await
        .unwrap()
}

async fn write(path: &Path, value: &str) {
    let mut connection = wal(path).await;
    sqlx::query("CREATE TABLE IF NOT EXISTS note (value TEXT)")
        .execute(&mut connection)
        .await
        .unwrap();
    sqlx::query("INSERT INTO note VALUES (?)")
        .bind(value)
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
}

async fn notes(path: &Path) -> Vec<String> {
    let mut connection = open(path).await.unwrap();
    sqlx::query_scalar("SELECT value FROM note")
        .fetch_all(&mut connection)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_backup_restores_every_database_and_keeps_what_it_replaced() {
    let root = tempfile::tempdir().unwrap();
    let backups = backups(root.path());
    let (server, news) = (&backups.databases[0].1, &backups.databases[2].1);
    write(server, "old").await;
    write(news, "old news").await;
    let settings = &backups.settings[0].1;
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(settings, "old settings").unwrap();
    backups.create("2026-01-01").await.unwrap();
    write(server, "new").await;
    std::fs::write(settings, "new settings").unwrap();

    let restored = backups
        .restore(&root.path().join("backups/2026-01-01"))
        .await
        .unwrap();

    assert_eq!(
        restored.files,
        [server.clone(), news.clone(), settings.clone()]
    );
    assert_eq!(
        restored.missing,
        ["orchestrator.db", "knowledge_mcp_settings.json"]
    );
    assert_eq!(std::fs::read_to_string(settings).unwrap(), "old settings");
    assert_eq!(notes(server).await, ["old"]);
    let kept = std::fs::read_dir(server.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().contains("before-restore"))
        .expect("the replaced database is kept");
    assert_eq!(notes(&kept).await, ["old", "new"]);
}

#[tokio::test]
async fn restore_refuses_a_database_in_use_or_a_damaged_backup() {
    let root = tempfile::tempdir().unwrap();
    let backups = backups(root.path());
    let server = &backups.databases[0].1;
    write(server, "live").await;
    backups.create("2026-01-01").await.unwrap();
    let day = root.path().join("backups/2026-01-01");

    let running = wal(server).await;
    let error = backups.restore(&day).await.unwrap_err();
    assert!(error.to_string().contains("stop the server"), "{error}");
    running.close().await.unwrap();

    let garbage = root.path().join("garbage.db");
    std::fs::write(&garbage, "not a database".repeat(100)).unwrap();
    assert!(backups.restore(&garbage).await.is_err());
    assert_eq!(notes(server).await, ["live"]);
}

#[tokio::test]
async fn a_damaged_or_deleted_live_database_is_replaced_without_its_old_log() {
    let root = tempfile::tempdir().unwrap();
    let backups = backups(root.path());
    let server = &backups.databases[0].1;
    write(server, "good").await;
    backups.create("2026-01-01").await.unwrap();
    let day = root.path().join("backups/2026-01-01");

    std::fs::write(server, "damaged".repeat(1000)).unwrap();
    backups.restore(&day).await.unwrap();
    assert_eq!(notes(server).await, ["good"]);

    std::fs::remove_file(server).unwrap();
    let log = suffixed(server, "-wal");
    std::fs::write(&log, "log of the deleted database").unwrap();
    backups.restore(&day).await.unwrap();
    assert!(!log.exists());
    assert_eq!(notes(server).await, ["good"]);
}

#[tokio::test]
async fn a_single_file_must_be_a_full_server_database() {
    let root = tempfile::tempdir().unwrap();
    let backups = backups(root.path());
    let server = &backups.databases[0].1;
    write(server, "live").await;

    let other = root.path().join("news.sqlite");
    write(&other, "news").await;
    let empty = root.path().join("empty.db");
    std::fs::write(&empty, "").unwrap();
    let snapshot = root.path().join("snapshot.db");
    write(&snapshot, "snapshot").await;
    let mut connection = open(&snapshot).await.unwrap();
    sqlx::raw_sql("CREATE TABLE providers (id INTEGER); PRAGMA user_version = 1;")
        .execute(&mut connection)
        .await
        .unwrap();
    for refused in [&other, &empty, &snapshot] {
        assert!(backups.restore(refused).await.is_err(), "{refused:?}");
    }
    assert_eq!(notes(server).await, ["live"]);

    sqlx::raw_sql("PRAGMA user_version = 0;")
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    backups.restore(&snapshot).await.unwrap();
    assert_eq!(notes(server).await, ["snapshot"]);
}

#[tokio::test]
async fn only_the_newest_days_are_kept_and_other_files_are_left_alone() {
    let root = tempfile::tempdir().unwrap();
    let backups = backups(root.path());
    write(&backups.databases[0].1, "x").await;
    std::fs::create_dir_all(root.path().join("backups/manual")).unwrap();
    for day in 1..=9 {
        backups.create(&format!("2026-01-0{day}")).await.unwrap();
    }
    let days = backups.days().unwrap();
    assert_eq!(days.len(), KEEP);
    assert!(days[0].ends_with("2026-01-03"));
    assert!(root.path().join("backups/manual").exists());
}
