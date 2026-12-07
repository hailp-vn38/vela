#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::*;
use crate::services::task_flow::tools::{
    pdf::SharedPdfState, sources::build_tools, youtube::YoutubeCollectorEnv,
};

const PLAYLIST_URL: &str = "https://www.youtube.com/playlist?list=PL1";
const FAKE_YTDLP: &str = r#"#!/bin/sh
for last; do :; done
case "$*" in
  *--flat-playlist*)
    printf 'vid-a\tIntroduction\nvid-b\tSecond Lesson\nvid-nosub\tNo Subtitles\nvid-reup\tIntroduction Again\n'
    exit 0 ;;
esac
id="${last##*v=}"
[ "$id" = "vid-nosub" ] && exit 0
[ "$id" = "vid-hang" ] && exec sleep 60
out=""
prev=""
for a in "$@"; do
  [ "$prev" = "-o" ] && out="$a"
  prev="$a"
done
dir="$(dirname "$out")"
body="$id"
[ "$id" = "vid-reup" ] && body="vid-a"
printf 'WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nTranscript body of %s\n' "$body" > "$dir/$id.en.vtt"
"#;

fn fake_ytdlp(dir: &Path) -> PathBuf {
    let path = dir.join("fake-yt-dlp");
    std::fs::write(&path, FAKE_YTDLP).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

async fn open_collector(
    dir: &Path,
    wiki: &Wiki,
    ledger: &CollectionLedger,
    on_saved: OnSourceSaved,
    command: &Path,
) -> ToolHarness {
    let youtube = Arc::new(
        YoutubeCollectorEnv::new(
            wiki.clone(),
            on_saved.clone(),
            dir.join("yt"),
            ledger.clone(),
        )
        .with_ytdlp(command, Duration::from_secs(1)),
    );
    let pdf = Arc::new(SharedPdfState::new(
        wiki.clone(),
        on_saved.clone(),
        dir.join("pdf"),
    ));
    ToolHarness::open(
        &dir.join("orch"),
        "collector",
        build_tools(wiki.clone(), on_saved, youtube, pdf),
    )
    .await
}

#[tokio::test]
async fn youtube_tools_restore_playlist_status_and_preserve_source_identity() {
    let dir = tempfile::tempdir().unwrap();
    let (wiki, ledger) = open_test_vault(dir.path()).await;
    let command = fake_ytdlp(dir.path());
    let paths = Arc::new(Mutex::new(Vec::new()));
    let on_saved = recording_callback(&paths);
    let collector = open_collector(
        &dir.path().join("first"),
        &wiki,
        &ledger,
        on_saved.clone(),
        &command,
    )
    .await;
    let list = collector
        .call("yt_list_playlist", json!({"url": PLAYLIST_URL}))
        .await;
    assert!(list.contains("TOTAL: 4"), "{list}");
    let read = collector
        .call("yt_fetch_transcript", json!({"video_id":"vid-a"}))
        .await;
    assert!(read.contains("Transcript body of vid-a"), "{read}");
    assert!(paths.lock().unwrap().is_empty());
    collector.close().await;

    let collector = open_collector(
        &dir.path().join("second"),
        &wiki,
        &ledger,
        on_saved,
        &command,
    )
    .await;
    let status = collector
        .call("collection_status", json!({"playlist_url": PLAYLIST_URL}))
        .await;
    assert!(status.contains("REMAINING: 4"), "{status}");
    let save = |id| json!({"video_id": id, "topic_folder":"trading/smc", "file_stem":"intro"});
    let first = collector.call("add_to_sources", save("vid-a")).await;
    let first_path = "sources/trading/smc/intro.md";
    assert!(
        first.contains(&format!("RAW_SOURCE_SAVED: {first_path}")),
        "{first}"
    );
    let original = wiki.files().read(first_path).unwrap().content;

    let repeated = collector
        .call(
            "add_to_sources",
            json!({
                "video_id":"vid-a", "title":"Renamed title", "topic_folder":"other/target",
            }),
        )
        .await;
    assert!(repeated.contains("SOURCE_ALREADY_EXISTS"), "{repeated}");
    let duplicate = collector.call("add_to_sources", save("vid-reup")).await;
    assert!(duplicate.contains("STATUS: duplicate_of"), "{duplicate}");
    let no_subs = collector.call("add_to_sources", save("vid-nosub")).await;
    assert!(no_subs.contains("NO_TRANSCRIPT"), "{no_subs}");

    let mut deferred = save("vid-b");
    deferred["ingest_to_wiki"] = json!(false);
    let other = collector.call("add_to_sources", deferred).await;
    let other_path = "sources/trading/smc/intro-vid-b.md";
    assert!(
        other.contains(&format!("RAW_SOURCE_SAVED: {other_path}")),
        "{other}"
    );
    assert_eq!(wiki.files().read(first_path).unwrap().content, original);
    assert_eq!(ledger.deferred_paths().await.unwrap(), [other_path]);
    assert_eq!(*paths.lock().unwrap(), [first_path]);
    let status = collector
        .call("collection_status", json!({"playlist_url": PLAYLIST_URL}))
        .await;
    assert!(
        status
            .contains("TOTAL: 4 | IN_SOURCES: 2 | DUPLICATE: 1 | REMAINING: 0 | NO_TRANSCRIPT: 1"),
        "{status}"
    );
    let resumed = collector
        .call(
            "add_to_sources",
            json!({
                "video_id": "vid-b", "topic_folder": "other/topic", "file_stem": "renamed",
                "ingest_to_wiki": true, "force": true,
            }),
        )
        .await;
    assert!(
        resumed.contains(&format!("RAW_SOURCE_SAVED: {other_path}")),
        "{resumed}"
    );
    assert!(ledger.deferred_paths().await.unwrap().is_empty());
    assert_eq!(*paths.lock().unwrap(), [first_path, other_path]);
    collector.close().await;
}

#[tokio::test]
async fn youtube_transcript_times_out_when_downloader_hangs() {
    let dir = tempfile::tempdir().unwrap();
    let (wiki, ledger) = open_test_vault(dir.path()).await;
    let command = fake_ytdlp(dir.path());
    let collector = open_collector(dir.path(), &wiki, &ledger, Arc::new(|_| {}), &command).await;
    let result = collector
        .call("yt_fetch_transcript", json!({"video_id": "vid-hang"}))
        .await;
    assert!(result.contains("YTDLP_TIMEOUT"), "{result}");
    collector.close().await;
}
