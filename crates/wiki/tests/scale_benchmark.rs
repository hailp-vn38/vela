use std::env;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use tempfile::tempdir;
use wiki::{Wiki, WikiConfig};

const FILE_COUNT: usize = 5_000;
const RAW_SOURCES: usize = 500;
const ENTITIES: usize = 250;
const CONCEPTS: usize = 250;
const SOURCE_SUMMARIES: usize = 1_500;
const SYNTHESES: usize = 2_500;

#[test]
fn wiki_scale_benchmark() {
    if env::var("WIKI_SCALE_BENCH").ok().as_deref() != Some("1") {
        return;
    }

    let temp = tempdir().unwrap();
    create_fixture(temp.path());

    let started = Instant::now();
    drop(Wiki::builder(WikiConfig::new(temp.path())).open().unwrap());
    let first_open = started.elapsed();

    let started = Instant::now();
    let wiki = Wiki::builder(WikiConfig::new(temp.path())).open().unwrap();
    let second_open = started.elapsed();

    let backlinks = measure(|| {
        wiki.graph()
            .backlinks("wiki/entities/entity-000.md")
            .unwrap()
    });
    let backlinks_cached = measure(|| {
        wiki.graph()
            .backlinks("wiki/entities/entity-000.md")
            .unwrap()
    });

    drop(wiki);
    let wiki = Wiki::builder(WikiConfig::new(temp.path())).open().unwrap();
    let graph_data = measure(|| wiki.graph().data(None).unwrap());
    let graph_data_cached = measure(|| wiki.graph().data(None).unwrap());
    let status = measure(|| wiki.maintain().status().unwrap());
    let lint = measure(|| wiki.maintain().lint().unwrap());

    println!(
        "WIKI_SCALE_BENCH files={FILE_COUNT} os={} arch={} first_open={} second_open={} graph_data={} graph_data_cached={} backlinks={} backlinks_cached={} status={} lint={}",
        env::consts::OS,
        env::consts::ARCH,
        format_duration(first_open),
        format_duration(second_open),
        format_duration(graph_data),
        format_duration(graph_data_cached),
        format_duration(backlinks),
        format_duration(backlinks_cached),
        format_duration(status),
        format_duration(lint),
    );
}

fn create_fixture(root: &Path) {
    for directory in [
        "sources",
        "wiki/entities",
        "wiki/concepts",
        "wiki/sources",
        "wiki/syntheses",
    ] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }

    for index in 0..RAW_SOURCES {
        write_page(
            root,
            &format!("sources/raw-{index:04}.md"),
            &format!("---\ntitle: Raw source {index:04}\n---\nSource body {index:04}.\n"),
        );
    }

    for index in 0..ENTITIES {
        let next = (index + 1) % ENTITIES;
        write_page(
            root,
            &format!("wiki/entities/entity-{index:03}.md"),
            &format!(
                "---\ntitle: Entity {index:03}\n---\nEntity details. [[entities/entity-{next:03}#Details|next]].\n"
            ),
        );
    }

    for index in 0..CONCEPTS {
        write_page(
            root,
            &format!("wiki/concepts/concept-{index:03}.md"),
            &format!(
                "---\ntitle: Concept {index:03}\n---\nConcept details. [[entities/entity-{index:03}]].\n"
            ),
        );
    }

    for index in 0..SOURCE_SUMMARIES {
        let source_metadata = if index < RAW_SOURCES {
            format!("source: sources/raw-{index:04}.md\n")
        } else {
            String::new()
        };
        let path = if index < RAW_SOURCES {
            format!("wiki/sources/raw-{index:04}.md")
        } else {
            format!("wiki/sources/summary-{index:04}.md")
        };
        write_page(
            root,
            &path,
            &format!(
                "---\ntitle: Source summary {index:04}\n{source_metadata}---\nSummary details. [[entities/entity-{:03}]].\n",
                index % ENTITIES
            ),
        );
    }

    for index in 0..SYNTHESES {
        write_page(
            root,
            &format!("wiki/syntheses/synthesis-{index:04}.md"),
            &format!(
                "---\ntitle: Synthesis {index:04}\n---\nSynthesis details. [[concepts/concept-{:03}]].\n",
                index % CONCEPTS
            ),
        );
    }

    assert_eq!(
        RAW_SOURCES + ENTITIES + CONCEPTS + SOURCE_SUMMARIES + SYNTHESES,
        FILE_COUNT
    );
}

fn write_page(root: &Path, path: &str, content: &str) {
    fs::write(root.join(path), content).unwrap();
}

fn measure<T>(run: impl FnOnce() -> T) -> Duration {
    let started = Instant::now();
    drop(run());
    started.elapsed()
}

fn format_duration(duration: Duration) -> String {
    format!("{:.3}s", duration.as_secs_f64())
}
