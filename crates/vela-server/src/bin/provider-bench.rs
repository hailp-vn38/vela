use std::{env, path::PathBuf, process::ExitCode};

use vela_server::benchmark::{
    AsrFeedMode, BenchmarkErrorCategory, Report, ReportSink, RunPolicy, Target, TargetMetrics,
    TtsBenchmarkMode, Workload, prepare,
};
use vela_server::providers::compiled_provider_adapter_registry;

const USAGE: &str = "Usage:\n  provider-bench tts provider|delivery [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]\n  provider-bench asr --workload P [--feed burst|realtime] [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]\n  provider-bench vad|llm --workload P [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]";

struct Args {
    target: Target,
    config: Option<PathBuf>,
    workload: Option<PathBuf>,
    output: Option<PathBuf>,
    overwrite: bool,
    policy: RunPolicy,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Ok(args) = parse_args_from(env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let target = args.target;
    let sink = ReportSink::new(args.output.clone(), args.overwrite);
    match run(args, target, &sink).await {
        Ok(report) => {
            print_summary(&report);
            ExitCode::SUCCESS
        }
        Err(category) => {
            sink.publish_failure(target.as_str(), category);
            eprintln!("PROVIDER BENCHMARK: FAIL ({})", category.as_str());
            ExitCode::FAILURE
        }
    }
}

fn parse_args_from(args: impl IntoIterator<Item = String>) -> Result<Args, ()> {
    let mut values = args.into_iter();
    let target = match values.next().as_deref() {
        Some("tts") => match values.next().as_deref().and_then(TtsBenchmarkMode::parse) {
            Some(TtsBenchmarkMode::Provider) => Target::TtsProvider,
            Some(TtsBenchmarkMode::Delivery) => Target::TtsDelivery,
            None => return Err(()),
        },
        Some("asr") => Target::Asr {
            feed: AsrFeedMode::Burst,
        },
        Some("vad") => Target::Vad,
        Some("llm") => Target::Llm,
        _ => return Err(()),
    };
    let mut parsed = Args {
        target,
        config: None,
        workload: None,
        output: None,
        overwrite: false,
        policy: RunPolicy::default(),
    };
    let (mut warmup_runs, mut runs) = (parsed.policy.warmup_runs, parsed.policy.runs);
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--config" => parsed.config = Some(next_path(&mut values)?),
            "--workload" => parsed.workload = Some(next_path(&mut values)?),
            "--output" => parsed.output = Some(next_path(&mut values)?),
            "--warmup-runs" => warmup_runs = next_usize(&mut values)?,
            "--runs" => runs = next_usize(&mut values)?,
            "--feed" => {
                let feed = match values.next().as_deref() {
                    Some("burst") => AsrFeedMode::Burst,
                    Some("realtime") => AsrFeedMode::Realtime,
                    _ => return Err(()),
                };
                if !matches!(parsed.target, Target::Asr { .. }) {
                    return Err(());
                }
                parsed.target = Target::Asr { feed };
            }
            "--overwrite" => parsed.overwrite = true,
            _ => return Err(()),
        }
    }
    if parsed.target.is_tts() == parsed.workload.is_some() {
        return Err(());
    }
    parsed.policy = RunPolicy::new(warmup_runs, runs).map_err(|_| ())?;
    Ok(parsed)
}

fn next_path(values: &mut impl Iterator<Item = String>) -> Result<PathBuf, ()> {
    let value = values
        .next()
        .filter(|value| !value.starts_with("--"))
        .ok_or(())?;
    Ok(value.into())
}

fn next_usize(values: &mut impl Iterator<Item = String>) -> Result<usize, ()> {
    values
        .next()
        .filter(|value| !value.starts_with("--"))
        .ok_or(())?
        .parse()
        .map_err(|_| ())
}

async fn run(
    args: Args,
    target: Target,
    sink: &ReportSink,
) -> Result<Report, BenchmarkErrorCategory> {
    let config_path = args.config.unwrap_or_else(|| {
        vela_server::config::env_var("VELA_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("config.toml"))
    });
    let workload = match args.workload {
        Some(path) => Workload::load(target, &path)?,
        None => Workload::builtin_tts(),
    };
    let prepared = prepare(
        target,
        &config_path,
        workload,
        &compiled_provider_adapter_registry(),
    )?;
    let report = prepared.run(args.policy).await?;
    sink.publish(&report)?;
    Ok(report)
}

fn print_summary(report: &Report) {
    println!("PROVIDER BENCHMARK: PASS");
    println!("target: {}", report.target);
    println!("workload_version: {}", report.workload_version);
    println!("runs: {}", report.runs);
    match &report.metrics {
        TargetMetrics::TtsProvider(metrics) => {
            print_median("processing_ms", metrics.processing_ms.as_ref());
            print_median("rtf", metrics.rtf.as_ref());
        }
        TargetMetrics::TtsDelivery(metrics) => {
            print_median("processing_ms", metrics.processing_ms.as_ref());
            print_median("rtf", metrics.rtf.as_ref());
        }
        TargetMetrics::Asr(metrics) => {
            print_median("wall_total_ms", metrics.wall_total_ms.as_ref());
            print_median("compute_rtf", metrics.compute_rtf.as_ref());
        }
        TargetMetrics::Vad(metrics) => {
            print_median("frame_latency_us", metrics.frame_latency_us.as_ref());
            print_median("compute_rtf", metrics.compute_rtf.as_ref());
        }
        TargetMetrics::Llm(metrics) => {
            print_median("ttft_ms", metrics.ttft_ms.as_ref());
            print_median("total_ms", metrics.total_ms.as_ref());
        }
    }
}

fn print_median(name: &str, summary: Option<&vela_server::benchmark::MetricSummary>) {
    if let Some(summary) = summary {
        println!("{name} median: {:.6}", summary.median);
    }
}

#[cfg(test)]
#[path = "provider_bench/tests.rs"]
mod cli_tests;
