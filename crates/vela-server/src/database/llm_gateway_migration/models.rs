//! Writes the `llm_gateway_models` rows of the converted legacy rows. A model ref that already has a
//! row is kept as it is. A later legacy row with the same model ref is a duplicate: it adds no row,
//! but its ref still moves to the shared model ref.

use std::collections::BTreeSet;

use sqlx::SqlitePool;

use super::{MigrationError, MigrationReport, legacy::LegacyRow};
use crate::providers::gateway_model::gateway_model_key;
use llm_gateway::GatewayModels;

pub(super) async fn write_models(
    pool: &SqlitePool,
    rows: Vec<LegacyRow>,
    report: &mut MigrationReport,
) -> Result<(), MigrationError> {
    let models = GatewayModels::new(Some(pool.clone()));
    let mut written: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let model_key = row.settings.model_ref.to_string();
        if written.contains(&model_key) {
            tracing::warn!(
                legacy_ref = %row.legacy_key,
                model_ref = %model_key,
                "llm gateway migration: duplicate model ref, the row read first keeps the settings"
            );
            report.duplicates.push(row.legacy_key.clone());
            link(report, &row);
            continue;
        }
        let existing = match models.get(&row.settings.model_ref).await {
            Ok(existing) => existing,
            Err(error) => {
                report.skipped.push(super::SkippedRow {
                    key: row.legacy_key.clone(),
                    reason: format!("model lookup failed: {error}"),
                });
                continue;
            }
        };
        if existing.is_some() {
            report.models_existing += 1;
        } else {
            match models.create(row.settings.clone()).await {
                Ok(_) => {
                    report.models_created += 1;
                    report.changes += 1;
                }
                Err(error) => {
                    report.skipped.push(super::SkippedRow {
                        key: row.legacy_key.clone(),
                        reason: format!("model row rejected: {error}"),
                    });
                    continue;
                }
            }
        }
        written.insert(model_key);
        link(report, &row);
    }
    Ok(())
}

/// Points the legacy ref at its pinned `gateway:` ref. Only rows whose model row exists get here.
fn link(report: &mut MigrationReport, row: &LegacyRow) {
    if row.base_url_set {
        tracing::warn!(
            legacy_ref = %row.legacy_key,
            "llm gateway migration dropped a base_url override; gateway models have none"
        );
        report.base_url_dropped.push(row.legacy_key.clone());
    }
    report.ref_map.insert(
        row.legacy_key.clone(),
        gateway_model_key(&row.pinned_ref),
    );
}
