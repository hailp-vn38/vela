use std::sync::Arc;
use std::time::Duration;

use orchestrator::{ModelRole, Task};
use serde_json::{Value, json};

use super::{Fx, text};
use crate::database::credentials::CredentialCipher;
use crate::database::wiki_reviews::{PASSED, REPAIR};
use crate::services::notification_hub::NotificationHub;

const PATH: &str = "sources/trading/smc/a.md";
const REVIEWER: &str = "wiki_reviewer";

fn missing(quote: &str) -> Value {
    json!([{
        "kind": "missing",
        "page": "wiki/sources/trading/smc/a.md",
        "quote": quote,
        "detail": "The transcript detail is on no page.",
    }])
}

impl Fx {
    /// The next two model calls are a reviewer handing in `findings` and ending its turn.
    fn script_review(&self, findings: Value) {
        let covered = i32::from(findings.as_array().unwrap().is_empty());
        self.gateway.push_tool_calls(
            "",
            vec![(
                "submit",
                "wiki_review_submit",
                json!({
                    "source": PATH, "sections_total": 1, "sections_covered": covered,
                    "findings": findings,
                }),
            )],
        );
        self.gateway.push_text("reviewed");
    }

    async fn state(&self) -> (String, i64) {
        let review = self.reviews.get(PATH).await.unwrap().unwrap();
        (review.state, review.repairs)
    }

    fn prompts(&self) -> Vec<String> {
        self.gateway
            .agent_requests()
            .iter()
            .flat_map(|request| &request.messages)
            .filter(|message| message.role == ModelRole::User)
            .map(|message| message.text.clone())
            .collect()
    }
}

fn ended(tasks: &[Task]) -> i64 {
    tasks.iter().filter_map(|t| t.finished_at).max().unwrap()
}

#[tokio::test]
async fn an_ingested_source_is_reviewed_before_the_synthesis() {
    let fx = Fx::reviewed().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    fx.script_review(json!([]));
    let handle = fx.start();

    let curators = fx.finished("wiki_curator", 1).await;
    let reviews = fx.finished(REVIEWER, 1).await;
    assert_eq!(reviews[0].references, [PATH]);
    assert!(curators[0].created_at >= ended(&reviews));
    assert_eq!(fx.state().await, (PASSED.into(), 0));
    fx.assert_count("wiki_ingestor", 1).await;
    handle.shutdown().await;
}

#[tokio::test]
async fn a_failed_review_is_repaired_once_and_reviewed_again() {
    let fx = Fx::reviewed().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    fx.script_review(missing("Transcript of a with enough words."));
    fx.gateway.push_response(text("repaired"));
    fx.script_review(json!([]));
    let handle = fx.start();

    let curators = fx.finished("wiki_curator", 1).await;
    let reviews = fx.finished(REVIEWER, 2).await;
    assert!(curators[0].created_at >= ended(&reviews));
    let ingests = fx.tasks_of("wiki_ingestor").await;
    assert_eq!(
        ingests[1].dedupe_key.as_deref(),
        Some("repair:sources/trading/smc/a.md")
    );
    assert_eq!(fx.state().await, (PASSED.into(), 1));
    let prompts = fx.prompts();
    for start in ["Sửa các trang Wiki", "Đối chiếu các trang Wiki"] {
        assert!(
            prompts
                .iter()
                .any(|p| p.starts_with(start) && p.contains("The transcript detail is on no page")),
            "{start}: {prompts:#?}"
        );
    }
    handle.shutdown().await;
}

#[tokio::test]
async fn a_second_failure_tells_a_person_once_and_waits_for_them() {
    let fx = Fx::reviewed().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    for _ in 0..2 {
        fx.script_review(missing("Transcript of a with enough words."));
        fx.gateway.push_response(text("repaired, or the synthesis"));
    }
    let handle = fx.start();
    let secrets = Arc::new(CredentialCipher::new(1, &[9; 32]).unwrap());
    handle.notify_through(NotificationHub::with_default_adapters(
        fx.database.clone(),
        secrets,
    ));

    fx.finished("wiki_curator", 1).await;
    assert_eq!(fx.state().await, ("needs_attention".into(), 1));
    fx.notify.notify_one();
    fx.assert_no_more(REVIEWER, 2, Duration::from_millis(400))
        .await;
    let (count, body): (i64, String) =
        sqlx::query_as("SELECT COUNT(*), MAX(body) FROM notifications_inbox WHERE source_id = ?1")
            .bind(PATH)
            .fetch_one(fx.database.pool())
            .await
            .unwrap();
    assert_eq!(count, 1);
    assert!(
        body.contains("The transcript detail is on no page"),
        "{body}"
    );

    // Rejected by the operator: one more repair and review.
    fx.gateway.push_response(text("repaired"));
    fx.script_review(json!([]));
    assert!(handle.reject_review(PATH).await.unwrap());
    fx.finished(REVIEWER, 3).await;
    assert_eq!(fx.state().await, (PASSED.into(), 1));
    assert!(!handle.reject_review(PATH).await.unwrap());
    handle.shutdown().await;
}

#[tokio::test]
async fn a_review_without_a_valid_verdict_does_not_pass_or_block_the_synthesis() {
    let fx = Fx::reviewed().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    for _ in 0..2 {
        fx.script_review(missing("This sentence is not in the source."));
    }
    let handle = fx.start();

    fx.finished("wiki_curator", 1).await;
    fx.assert_count(REVIEWER, 2).await;
    fx.assert_count("wiki_ingestor", 1).await;
    assert_eq!(fx.state().await, ("needs_attention".into(), 0));
    let review = fx.reviews.get(PATH).await.unwrap().unwrap();
    assert!(review.findings.is_empty());
    handle.shutdown().await;
}

#[tokio::test]
async fn a_provider_fault_does_not_spend_the_repair() {
    let fx = Fx::reviewed().await;
    fx.add_source("trading/smc", "a", None);
    fx.script_ingest();
    fx.script_review(missing("Transcript of a with enough words."));
    fx.gateway
        .push_error(orchestrator::GatewayError::NotConfigured);
    let handle = fx.start();

    fx.finished("wiki_ingestor", 2).await;
    fx.assert_no_more(REVIEWER, 1, Duration::from_millis(400))
        .await;
    assert_eq!(fx.state().await, (REPAIR.into(), 0));
    handle.shutdown().await;
}

#[tokio::test]
async fn sources_ingested_before_reviews_existed_are_left_alone() {
    let fx = Fx::reviewed().await;
    let path = fx.add_source("trading/smc", "a", None);
    fx.summarize(&path);
    let handle = fx.start();

    fx.finished("wiki_curator", 1).await;
    fx.assert_count(REVIEWER, 0).await;
    assert!(fx.reviews.get(PATH).await.unwrap().is_none());
    handle.shutdown().await;
}
