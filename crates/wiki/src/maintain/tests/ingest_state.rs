use super::{ingest, open, save_video};
use crate::maintain::SourceIngestState;
use std::time::Duration;
use tempfile::TempDir;

#[test]
fn ingest_state_lists_pending_sources() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    for (stem, id) in [("a", "vid-a"), ("b", "vid-b"), ("c", "vid-c")] {
        save_video(&wiki, stem, id);
    }
    ingest(&wiki, "b", vec![]);

    let state = wiki.maintain().ingest_state().unwrap();
    let pending: Vec<&str> = state.pending.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(
        pending,
        ["sources/trading/smc/a.md", "sources/trading/smc/c.md"]
    );
    assert!(state.pending.iter().all(|p| p.incomplete.is_none()));
    assert_eq!(state.ingested_sources.len(), 1);
    assert_eq!(state.ingested_sources[0].path, "sources/trading/smc/b.md");
    assert!(state.ingested_sources[0].modified_ms > 0);
    assert_eq!(state.status.sources, 3);
    assert!(state.status.pages >= 1);
}

#[test]
fn a_summary_with_missing_concept_pages_is_an_incomplete_ingest() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    save_video(&wiki, "one", "vid-1");
    ingest(&wiki, "one", vec!["order-flow".to_string()]);

    let found = wiki
        .maintain()
        .find_source_by_frontmatter("video_id", "vid-1")
        .unwrap()
        .unwrap();
    assert_eq!(found.ingest_state, SourceIngestState::Incomplete);
    let state = wiki.maintain().ingest_state().unwrap();
    let note = state.pending[0].incomplete.as_ref().unwrap();
    assert_eq!(note.wiki_rel_path, "wiki/sources/trading/smc/one.md");
    assert_eq!(note.missing_targets, ["concepts/order-flow"]);
    assert!(!note.source_updated);

    wiki.files()
        .write(
            "wiki/concepts/order-flow.md",
            "---\ntitle: Order Flow\ncategory: concept\n---\n\nOrder flow page.\n",
            None,
        )
        .unwrap();
    let found = wiki
        .maintain()
        .find_source_by_frontmatter("video_id", "vid-1")
        .unwrap()
        .unwrap();
    assert_eq!(found.ingest_state, SourceIngestState::Ingested);
}

#[test]
fn finds_a_source_by_identity_regardless_of_its_file_name() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    save_video(&wiki, "renamed-after-restart", "vid-A");
    let maintain = wiki.maintain();

    let found = maintain
        .find_source_by_frontmatter("video_id", "vid-A")
        .unwrap()
        .unwrap();
    assert_eq!(found.path, "sources/trading/smc/renamed-after-restart.md");
    assert_eq!(found.ingest_state, SourceIngestState::NotIngested);
    assert!(
        maintain
            .find_source_by_frontmatter("video_id", "vid-unknown")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        maintain.sources_by_frontmatter("video_id").unwrap(),
        [(
            "sources/trading/smc/renamed-after-restart.md".to_string(),
            "vid-A".to_string()
        )]
    );
    assert!(
        maintain
            .sources_by_frontmatter("bad key")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn updating_an_ingested_source_makes_it_pending_again() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    save_video(&wiki, "one", "vid-1");
    ingest(&wiki, "one", vec![]);
    assert!(wiki.maintain().ingest_state().unwrap().pending.is_empty());

    std::thread::sleep(Duration::from_millis(250));
    save_video(&wiki, "one", "vid-1");
    let state = wiki.maintain().ingest_state().unwrap();
    assert_eq!(state.pending.len(), 1);
    assert!(state.pending[0].incomplete.as_ref().unwrap().source_updated);
    assert!(state.ingested_sources.is_empty());
}

#[test]
fn topics_without_a_synthesis_are_listed_until_one_is_written() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    save_video(&wiki, "one", "vid-1");
    ingest(&wiki, "one", vec![]);
    let state = wiki.maintain().ingest_state().unwrap();
    assert_eq!(state.unsynthesized_topics, ["trading/smc"]);

    wiki.files()
        .write(
            "wiki/syntheses/smc-synthesis.md",
            "---\ntitle: SMC\ncategory: synthesis\ntopic: smc\ndomain: trading\n---\n\nSee [[sources/trading/smc/one]].\n",
            None,
        )
        .unwrap();
    assert!(
        wiki.maintain()
            .ingest_state()
            .unwrap()
            .unsynthesized_topics
            .is_empty()
    );
}

#[test]
fn synthesis_body_covers_only_the_topic_it_mentions() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files()
        .write(
            "wiki/sources/trading/smc/one.md",
            "---\ncategory: source_summary\ndomain: trading\ntopic: smc\n---\nSMC source summary.\n",
            None,
        )
        .unwrap();
    wiki.files()
        .write(
            "wiki/sources/finance/forex/two.md",
            "---\ncategory: source_summary\ndomain: finance\ntopic: forex\n---\nForex source summary.\n",
            None,
        )
        .unwrap();
    wiki.files()
        .write(
            "wiki/syntheses/overview.md",
            "---\ncategory: synthesis\n---\nThe SMC model is useful.\n",
            None,
        )
        .unwrap();

    let state = wiki.maintain().ingest_state().unwrap();
    assert_eq!(state.unsynthesized_topics, ["finance/forex"]);
}
