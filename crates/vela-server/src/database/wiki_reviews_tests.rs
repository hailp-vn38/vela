use super::wiki_reviews::{Finding, FindingKind, PASSED, PENDING, REPAIR, WikiReviews};
use super::{Database, DatabaseConfig};

const SOURCE: &str = "sources/a/b/c.md";

async fn open() -> (tempfile::TempDir, WikiReviews) {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::connect(&DatabaseConfig {
        url: format!("sqlite://{}", dir.path().join("voice-agent.db").display()),
        ..DatabaseConfig::default()
    })
    .await
    .unwrap();
    (dir, WikiReviews::new(database.pool().clone()))
}

fn finding() -> Finding {
    Finding {
        kind: FindingKind::Missing,
        page: "wiki/concepts/a.md".into(),
        quote: "twelve characters".into(),
        detail: "Not on any page.".into(),
    }
}

async fn state(reviews: &WikiReviews) -> (String, i64) {
    let review = reviews.get(SOURCE).await.unwrap().unwrap();
    (review.state, review.repairs)
}

#[tokio::test]
async fn a_source_is_repaired_once_and_then_needs_a_person() {
    let (_dir, reviews) = open().await;
    assert_eq!(
        reviews.submit(SOURCE, (1, 1), &[]).await.unwrap(),
        None,
        "a source nobody queued takes no verdict"
    );
    reviews.queue(SOURCE, "h1", false).await.unwrap();
    let verdict = reviews.submit(SOURCE, (1, 2), &[finding()]).await.unwrap();
    assert_eq!(verdict.as_deref(), Some(REPAIR));

    reviews.repair_started(SOURCE).await.unwrap();
    reviews.repair_undone(SOURCE).await.unwrap();
    assert_eq!(state(&reviews).await, (REPAIR.into(), 0));
    reviews.repair_started(SOURCE).await.unwrap();
    assert_eq!(state(&reviews).await, (PENDING.into(), 1));

    // Ingested again with the same content: the repair stays spent.
    reviews.queue(SOURCE, "h1", false).await.unwrap();
    let verdict = reviews.submit(SOURCE, (1, 2), &[finding()]).await.unwrap();
    assert_eq!(verdict.as_deref(), Some("needs_attention"));
    assert_eq!(reviews.unnotified().await.unwrap().len(), 1);
    reviews.mark_notified(SOURCE).await.unwrap();
    assert!(reviews.unnotified().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_accepted_review_stays_closed_until_the_source_changes() {
    let (_dir, reviews) = open().await;
    reviews.queue(SOURCE, "h1", false).await.unwrap();
    assert!(!reviews.accept(SOURCE).await.unwrap());
    reviews.review_ended(SOURCE).await.unwrap();
    assert_eq!(state(&reviews).await.0, PENDING);
    reviews.review_ended(SOURCE).await.unwrap();
    assert_eq!(state(&reviews).await.0, "needs_attention");
    assert!(reviews.accept(SOURCE).await.unwrap());

    reviews.queue(SOURCE, "h1", false).await.unwrap();
    assert_eq!(state(&reviews).await.0, "accepted");
    reviews.queue(SOURCE, "h2", false).await.unwrap();
    assert_eq!(state(&reviews).await, (PENDING.into(), 0));
    reviews.submit(SOURCE, (2, 2), &[]).await.unwrap();
    assert_eq!(state(&reviews).await.0, PASSED);
}
