use super::open;
use crate::maintain::{LogAction, NewLogEntry, TemplateId};
use tempfile::TempDir;

#[test]
fn append_log_then_recent_logs_returns_newest_first() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let maintain = wiki.maintain();
    for title in ["first", "second", "third"] {
        maintain
            .append_log(NewLogEntry {
                action: LogAction::Ingest,
                title: title.to_string(),
                details: vec![format!("detail of {title}")],
            })
            .unwrap();
    }
    let recent = maintain.recent_logs(2).unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].title, "third");
    assert_eq!(recent[0].action, "ingest");
    assert_eq!(recent[0].details, ["detail of third"]);
    assert_eq!(recent[1].title, "second");
    assert!(wiki.files().exists("wiki/log.md").unwrap());
}

#[test]
fn recent_logs_is_empty_without_a_log() {
    let dir = TempDir::new().unwrap();
    assert!(
        open(dir.path())
            .maintain()
            .recent_logs(5)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn log_does_not_appear_in_index_md() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    wiki.files().write("wiki/a.md", "# A\n", None).unwrap();
    wiki.maintain()
        .append_log(NewLogEntry {
            action: LogAction::Update,
            title: "x".into(),
            details: vec![],
        })
        .unwrap();
    let index = wiki.files().read("wiki/index.md").unwrap().content;
    assert!(!index.contains("[[wiki/log"));
}

#[test]
fn schema_defaults_then_round_trips() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let maintain = wiki.maintain();
    assert!(maintain.schema().unwrap().starts_with("# LLM Wiki Schema"));
    maintain.set_schema("# Mine\n").unwrap();
    assert_eq!(maintain.schema().unwrap(), "# Mine\n");
    assert!(dir.path().join("SCHEMA.md").is_file());
}

#[test]
fn apply_template_writes_the_template_schema_for_every_id() {
    let dir = TempDir::new().unwrap();
    let wiki = open(dir.path());
    let maintain = wiki.maintain();
    let expected = [
        (TemplateId::Research, "# Wiki Schema — Research Deep-Dive"),
        (TemplateId::Reading, "# Wiki Schema — Reading Companion"),
        (TemplateId::Personal, "# Wiki Schema — Personal Growth"),
        (
            TemplateId::Business,
            "# Wiki Schema — Business & Engineering Team",
        ),
        (
            TemplateId::General,
            "# Wiki Schema — General Knowledge Base",
        ),
    ];
    for (id, heading) in expected {
        let template = maintain.apply_template(id).unwrap();
        let schema = maintain.schema().unwrap();
        assert_eq!(schema, template.schema_md);
        assert!(schema.starts_with(heading), "{id:?}: {}", &schema[..60]);
    }
}
