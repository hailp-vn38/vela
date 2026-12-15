//! One migration run, in order: convert the rows, move every ref, then retire the converted rows.

use sqlx::SqlitePool;

use super::{
    MigrationError, MigrationReport, MigrationSources, files, legacy, models, refs, retire, usage,
};

pub(crate) async fn migrate(
    pool: &SqlitePool,
    sources: &MigrationSources<'_>,
) -> Result<MigrationReport, MigrationError> {
    let mut report = MigrationReport::default();
    // First, so an alias that 0155 left without a provider cannot hold the alias rebuild back.
    report.changes += retire::drop_orphaned_aliases(pool).await?;
    let accounts = legacy::account_vendors(pool).await?;
    let collected = legacy::collect(pool, &accounts).await?;
    for skipped in &collected.skipped {
        tracing::warn!(
            legacy_ref = %skipped.key,
            reason = %skipped.reason,
            "llm gateway migration left a row unchanged"
        );
    }
    report.skipped = collected.skipped;
    models::write_models(pool, collected.rows, &mut report).await?;
    report.changes += refs::rewrite_database_refs(pool, &report.ref_map).await?;
    report.changes += usage::canonicalize_inference_usage(pool).await?;
    report.changes += usage::merge_llm_usage(pool, &report.ref_map).await?;
    let file_changes = [
        files::rewrite_agent_settings(sources.store_dir, &report.ref_map),
        files::rewrite_orchestrator_runs(sources.store_dir, &report.ref_map).await,
        files::rewrite_news_settings(sources.news_db, &report.ref_map).await,
    ];
    for changes in file_changes {
        match changes {
            Some(changes) => report.changes += changes,
            None => report.retire_deferred = true,
        }
    }
    // A converted row is the only record of its legacy ref. Deleting it while a file still names
    // that ref would leave the ref unresolvable, so the rows wait for a run that moves every ref.
    if report.retire_deferred {
        tracing::warn!(
            "llm gateway migration keeps the legacy rows: a store file could not be updated"
        );
    } else {
        report.changes += retire::retire_converted_rows(pool, &report.ref_map).await?;
    }
    Ok(report)
}
