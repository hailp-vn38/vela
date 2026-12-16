use super::*;
use crate::{
    config::DatabaseConfig,
    database::Database,
    providers::llm::{TokenUsage, UsageSource},
};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

#[derive(Debug)]
struct FakeClock(AtomicI64);

impl UsageClock for FakeClock {
    fn now_seconds(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

async fn database() -> Database {
    Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .expect("connect in-memory database")
}

fn entry(usage: Option<TokenUsage>) -> UsageEntry {
    UsageEntry {
        provider_key: "openai_demo".into(),
        provider_id: Some(41),
        model: "gpt-test".into(),
        source: UsageSource::Voice,
        outcome: UsageOutcome::Success(usage),
    }
}

#[tokio::test]
async fn llm_usage_query_includes_the_unflushed_tail() {
    let database = database().await;
    let ledger =
        LlmUsageLedger::with_clock(database, Arc::new(FakeClock(AtomicI64::new(1_700_000_123))));
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 120,
        output_tokens: 31,
        cached_input_tokens: Some(16),
        reasoning_tokens: Some(7),
    })));

    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: Some("openai_demo".into()),
        })
        .await
        .expect("query usage");

    assert_eq!(report.totals.requests, 1);
    assert_eq!(report.totals.input_tokens, 120);
    assert_eq!(report.totals.output_tokens, 31);
    assert_eq!(report.totals.cached_input_tokens, 16);
    assert_eq!(report.totals.reasoning_tokens, 7);
    assert_eq!(report.series.len(), 1);
    assert_eq!(report.by_model[0].model, "gpt-test");
    assert_eq!(report.by_source[0].source, UsageSource::Voice);
}

#[tokio::test]
async fn llm_usage_totals_by_provider_include_flushed_and_unflushed_rows() {
    let database = database().await;
    let ledger =
        LlmUsageLedger::with_clock(database, Arc::new(FakeClock(AtomicI64::new(1_700_000_123))));
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 10,
        output_tokens: 3,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    ledger.flush().await.expect("persist first provider row");

    let mut second_provider = entry(Some(TokenUsage {
        input_tokens: 5,
        output_tokens: 2,
        cached_input_tokens: None,
        reasoning_tokens: None,
    }));
    second_provider.provider_key = "config:llm:backup".into();
    second_provider.provider_id = None;
    ledger.record(second_provider);

    let totals = ledger
        .totals_by_provider(1_699_999_200, 1_700_010_000)
        .await
        .expect("query provider totals");
    assert_eq!(totals.len(), 2);
    assert_eq!(totals[0].provider_key, "config:llm:backup");
    assert_eq!(totals[0].counts.requests, 1);
    assert_eq!(totals[0].counts.input_tokens, 5);
    assert_eq!(totals[1].provider_key, "openai_demo");
    assert_eq!(totals[1].counts.requests, 1);
    assert_eq!(totals[1].counts.input_tokens, 10);
    assert_eq!(
        ledger
            .provider_keys_since(1_699_999_200)
            .await
            .expect("query active provider keys"),
        ["config:llm:backup".to_owned(), "openai_demo".to_owned()]
            .into_iter()
            .collect()
    );
}

#[tokio::test]
async fn llm_usage_repeated_flushes_accumulate_in_the_same_hourly_bucket() {
    let database = database().await;
    let ledger =
        LlmUsageLedger::with_clock(database, Arc::new(FakeClock(AtomicI64::new(1_700_000_123))));
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 10,
        output_tokens: 4,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    ledger.flush().await.expect("first flush");
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 3,
        output_tokens: 2,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    ledger.flush().await.expect("second flush");

    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: Some("openai_demo".into()),
        })
        .await
        .expect("query usage");
    assert_eq!(report.totals.requests, 2);
    assert_eq!(report.totals.input_tokens, 13);
    assert_eq!(report.totals.output_tokens, 6);
}

#[tokio::test]
async fn llm_usage_without_upstream_counts_as_unknown_not_zero_usage() {
    let database = database().await;
    let ledger =
        LlmUsageLedger::with_clock(database, Arc::new(FakeClock(AtomicI64::new(1_700_000_123))));
    ledger.record(entry(None));

    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query usage");
    assert_eq!(report.totals.requests, 1);
    assert_eq!(report.totals.usage_unknown, 1);
    assert_eq!(report.totals.input_tokens, 0);
    assert_eq!(report.totals.output_tokens, 0);
}

#[tokio::test]
async fn llm_usage_failed_flush_keeps_pending_buckets_for_the_next_attempt() {
    let database = database().await;
    let ledger = LlmUsageLedger::with_clock(
        database.clone(),
        Arc::new(FakeClock(AtomicI64::new(1_700_000_123))),
    );
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 23,
        output_tokens: 5,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    sqlx::query("DROP TABLE llm_usage_hourly")
        .execute(database.pool())
        .await
        .expect("remove table to cause one flush failure");
    assert!(ledger.flush().await.is_err());

    sqlx::raw_sql(
        "CREATE TABLE llm_usage_hourly (
            provider_key TEXT NOT NULL, provider_id INTEGER, model TEXT NOT NULL,
            source TEXT NOT NULL, hour_start INTEGER NOT NULL,
            requests INTEGER NOT NULL DEFAULT 0, failed_requests INTEGER NOT NULL DEFAULT 0,
            usage_unknown INTEGER NOT NULL DEFAULT 0, input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0, cached_input_tokens INTEGER NOT NULL DEFAULT 0,
            reasoning_tokens INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (provider_key, model, source, hour_start)
        ) WITHOUT ROWID",
    )
    .execute(database.pool())
    .await
    .expect("restore usage table");
    ledger.flush().await.expect("retry pending flush");
    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query persisted usage");
    assert_eq!(report.totals.input_tokens, 23);
}

#[tokio::test]
async fn llm_usage_cancelled_flush_restores_its_taken_batch() {
    let database = database().await;
    let ledger = LlmUsageLedger::with_clock(
        database.clone(),
        Arc::new(FakeClock(AtomicI64::new(1_700_000_123))),
    );
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 17,
        output_tokens: 6,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    let blocker = database
        .pool()
        .begin()
        .await
        .expect("hold the only SQLite connection");
    let flushing = {
        let ledger = ledger.clone();
        tokio::spawn(async move { ledger.flush().await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    flushing.abort();
    assert!(
        flushing
            .await
            .expect_err("flush task is cancelled")
            .is_cancelled()
    );
    blocker.rollback().await.expect("release SQLite connection");

    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query restored pending usage");
    assert_eq!(report.totals.input_tokens, 17);
}

#[tokio::test]
async fn llm_usage_records_group_on_utc_hour_boundaries() {
    let database = database().await;
    let clock = Arc::new(FakeClock(AtomicI64::new(3_599)));
    let ledger = LlmUsageLedger::with_clock(database, clock.clone());
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 1,
        output_tokens: 0,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    clock.0.store(3_600, Ordering::SeqCst);
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 2,
        output_tokens: 0,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));

    let report = ledger
        .query(UsageFilter {
            since: 0,
            until: 7_200,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query usage");
    assert_eq!(report.series.len(), 2);
    assert_eq!(report.series[0].period_start, 0);
    assert_eq!(report.series[1].period_start, 3_600);
}

#[tokio::test]
async fn llm_usage_retention_deletes_only_rows_older_than_the_cutoff() {
    let database = database().await;
    let ledger = LlmUsageLedger::with_clock(
        database.clone(),
        Arc::new(FakeClock(AtomicI64::new(1_700_000_123))),
    );
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 9,
        output_tokens: 4,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    ledger.flush().await.expect("flush old usage row");
    sqlx::query("UPDATE llm_usage_hourly SET hour_start = 1")
        .execute(database.pool())
        .await
        .expect("make row old");
    sqlx::query(
        "INSERT INTO llm_usage_hourly (provider_key, model, source, hour_start, requests) VALUES ('openai_demo', 'gpt-test', 'voice', 5000, 1)",
    )
    .execute(database.pool())
    .await
    .expect("insert retained row");

    database
        .delete_usage_before(4_000)
        .await
        .expect("run retention");
    let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM llm_usage_hourly")
        .fetch_one(database.pool())
        .await
        .expect("count retained rows");
    assert_eq!(remaining, 1);
}

#[tokio::test]
async fn llm_usage_graceful_shutdown_flushes_the_pending_tail() {
    let database = database().await;
    let ledger = Arc::new(LlmUsageLedger::with_clock(
        database,
        Arc::new(FakeClock(AtomicI64::new(1_700_000_123))),
    ));
    ledger.record(entry(Some(TokenUsage {
        input_tokens: 29,
        output_tokens: 8,
        cached_input_tokens: None,
        reasoning_tokens: None,
    })));
    let lifecycle = crate::lifecycle::RuntimeLifecycle::new(std::time::Duration::from_secs(30));
    lifecycle.observe_llm_usage(&ledger);

    let report = lifecycle.shutdown().await;
    assert!(report.llm_usage_flushed);
    let persisted = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query shutdown-flushed usage");
    assert_eq!(persisted.totals.input_tokens, 29);
    assert_eq!(persisted.totals.output_tokens, 8);
}

#[tokio::test]
async fn llm_usage_failed_calls_count_as_requests_and_failures() {
    let database = database().await;
    let ledger =
        LlmUsageLedger::with_clock(database, Arc::new(FakeClock(AtomicI64::new(1_700_000_123))));
    ledger.record(UsageEntry {
        outcome: UsageOutcome::Failed,
        ..entry(None)
    });

    let report = ledger
        .query(UsageFilter {
            since: 1_700_000_000,
            until: 1_700_010_000,
            bucket: UsageBucket::Hour,
            provider_key: None,
        })
        .await
        .expect("query failed request");
    assert_eq!(report.totals.requests, 1);
    assert_eq!(report.totals.failed_requests, 1);
    assert_eq!(report.totals.usage_unknown, 0);
}

#[test]
fn llm_usage_inference_api_source_round_trips_through_as_str_parse_and_serde() {
    assert_eq!(UsageSource::InferenceApi.as_str(), "inference_api");
    assert_eq!(
        UsageSource::parse("inference_api"),
        Some(UsageSource::InferenceApi)
    );
    let json = serde_json::to_string(&UsageSource::InferenceApi).expect("serialize source");
    assert_eq!(json, "\"inference_api\"");
    let decoded: UsageSource = serde_json::from_str(&json).expect("deserialize source");
    assert_eq!(decoded, UsageSource::InferenceApi);
}
