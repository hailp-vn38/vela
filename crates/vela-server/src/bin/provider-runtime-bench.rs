//! Offline native pool readiness measurement; run under an OS peak-RSS measurement tool.
use std::{sync::Arc, time::Instant};
use vela_server::{
    config::{AppConfig, BenchmarkTarget, DeclaredProviders},
    database::{DesiredProvider, secrets::EnvSecretResolver},
    providers::compiled_provider_adapter_registry,
    services::provider_runtime::{FactoryMaterializer, RuntimeMaterializer},
    workers::WorkerSupervisor,
};

use vela_server::benchmark::ReportSink;

#[derive(Debug, PartialEq, Eq)]
struct Args {
    positional: Vec<String>,
    client_only: bool,
    hold_ms: Option<u64>,
    output: Option<std::path::PathBuf>,
    overwrite: bool,
}

/// Resident bytes currently mapped by this process. `/usr/bin/time -l` reports a peak for the whole
/// process lifetime; a runtime that stays `Ready` is better described by its retained size, which
/// is what this reads.
fn resident_bytes() -> u64 {
    let output = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default();
    output.parse::<u64>().unwrap_or(0).saturating_mul(1024)
}

/// The provider the qualification config declares under `[providers.<kind>.instances.<key>]`, as
/// the credential-free snapshot a database row would give.
fn declared_snapshot(
    declared: &DeclaredProviders,
    kind: &str,
    key: &str,
) -> Option<DesiredProvider> {
    let providers = &declared.providers;
    let value = match kind {
        "speaker" => serde_json::to_value(providers.speaker.instances.get(key)?),
        "vad" => serde_json::to_value(providers.vad.instances.get(key)?),
        "asr" => serde_json::to_value(providers.asr.instances.get(key)?),
        "llm" => serde_json::to_value(providers.llm.instances.get(key)?),
        "tts" => serde_json::to_value(providers.tts.instances.get(key)?),
        _ => return None,
    }
    .ok()?;
    let mut object = value.as_object()?.clone();
    let adapter = object.remove("adapter")?.as_str()?.to_owned();
    object.remove("preload");
    Some(DesiredProvider {
        id: 0,
        key: key.into(),
        kind: kind.into(),
        adapter,
        config_json: serde_json::to_string(&object).ok()?,
        secret_ref: None,
        revision: 1,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = parse_args(std::env::args().skip(1))?;
    let mut positional = args.positional.iter();
    let config_path = positional.next().expect("validated positional arguments");
    let kind = positional.next().expect("validated positional arguments");
    let key = positional.next().expect("validated positional arguments");
    let client_only = args.client_only;
    let hold_ms = args.hold_ms;
    let target = match kind.as_str() {
        "vad" => BenchmarkTarget::VadProvider,
        "llm" => BenchmarkTarget::LlmProvider,
        "tts" => BenchmarkTarget::TtsProvider,
        _ => BenchmarkTarget::AsrProvider,
    };
    let (config, declared) = AppConfig::load_for_benchmark(config_path, target)
        .map_err(|_| "invalid qualification config")?;
    let snapshot =
        declared_snapshot(&declared, kind, key).ok_or("invalid qualification provider")?;
    if !client_only
        && compiled_provider_adapter_registry()
            .registration(&snapshot.adapter)
            .is_some_and(|registration| registration.supports_credential)
    {
        return Err("native offline providers only".into());
    }
    let supervisor = Arc::new(WorkerSupervisor::start([]));
    // This harness measures peak memory without creating a manager reservation. Its estimate
    // field is deliberately unused by build; measured values belong in deployment config.
    let builder = FactoryMaterializer::new(
        Arc::new(config),
        Arc::new(EnvSecretResolver),
        [(snapshot.adapter.clone(), u64::MAX)].into_iter().collect(),
        supervisor,
    )?;
    let physical_capacity = builder.plan(&snapshot)?.physical_capacity;
    // Mirror the manager: prepare inside the measured window, then hand the result to build.
    let started = Instant::now();
    let prepared = builder.prepare_artifacts(&snapshot)?;
    let prepared_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let resource = builder.build(
        &snapshot,
        prepared,
        vela_server::workers::ProviderRuntimeAdmission::new(physical_capacity, 1),
        None,
    )?;
    let ready_ms = started.elapsed().as_secs_f64() * 1000.0;
    let timings = resource.materialization_timings();
    let readiness = resource.readiness();
    let diagnostics = builder.diagnostics();
    if let Some(hold_ms) = hold_ms {
        std::thread::sleep(std::time::Duration::from_millis(hold_ms));
    }
    let ready_resident_bytes = resident_bytes();
    if !resource.unload() {
        return Err("native teardown unacknowledged".into());
    }
    let report = serde_json::json!({
        "schema_version":2,
        "adapter":snapshot.adapter,
        "artifact_prepare_ms":prepared_ms,
        "ready_ms":ready_ms,
        "total_load_ms":prepared_ms + ready_ms,
        "provider_contract_ms":timings.provider_contract.as_secs_f64() * 1000.0,
        "worker_session_init_ms":readiness.initialization.as_secs_f64() * 1000.0,
        "worker_warmup_ms":readiness.warmup.as_secs_f64() * 1000.0,
        "physical_replicas":physical_capacity,
        "asset_ensures":diagnostics.asset_ensures,
        "ready_resident_bytes":ready_resident_bytes,
        "unload_acknowledged":true,
        "client_only":client_only
    });
    let sink = ReportSink::new(args.output.clone(), args.overwrite);
    sink.publish(&report)
        .map_err(|category| std::io::Error::other(category.as_str()))?;
    if args.output.is_none() {
        println!("{}", report);
    }
    Ok(())
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, Box<dyn std::error::Error>> {
    let mut args = args.into_iter();
    let positional: Vec<_> = args.by_ref().take(3).collect();
    let mut parsed = Args {
        positional,
        client_only: false,
        hold_ms: None,
        output: None,
        overwrite: false,
    };
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--client-only" => parsed.client_only = true,
            "--hold-ms" => {
                parsed.hold_ms = Some(
                    args.next()
                        .ok_or("--hold-ms requires a millisecond count")?
                        .parse::<u64>()
                        .map_err(|_| "--hold-ms requires a millisecond count")?,
                );
            }
            "--output" => {
                parsed.output = Some(
                    args.next()
                        .filter(|value| !value.starts_with("--"))
                        .ok_or("--output requires a path")?
                        .into(),
                )
            }
            "--overwrite" => parsed.overwrite = true,
            unknown => return Err(format!("unknown option {unknown}").into()),
        }
    }
    if parsed.positional.len() != 3 {
        return Err(
            "usage: provider-runtime-bench CONFIG KIND KEY [--client-only] [--hold-ms N] [--output P] [--overwrite]".into(),
        );
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "provider_runtime_bench/tests.rs"]
mod tests;
