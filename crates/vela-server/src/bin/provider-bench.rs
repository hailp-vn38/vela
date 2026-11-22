use std::{env, path::PathBuf, process::ExitCode};

use vela_server::benchmark::{
    BenchmarkErrorCategory, Report, ReportSink, RunPolicy, Target, TargetMetrics, TtsBenchmarkMode,
    Workload, prepare,
};
use vela_server::providers::compiled_provider_adapter_registry;

struct Args {
    mode: TtsBenchmarkMode,
    config: Option<PathBuf>,
    output: Option<PathBuf>,
    overwrite: bool,
    warmup_runs: usize,
    runs: usize,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Ok(args) = parse_args() else {
        eprintln!(
            "provider-bench tts provider|delivery [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]"
        );
        return ExitCode::from(2);
    };
    let target = if args.mode == TtsBenchmarkMode::Provider {
        Target::TtsProvider
    } else {
        Target::TtsDelivery
    };
    let sink = ReportSink::new(args.output.clone(), args.overwrite);
    match run(args, target, &sink).await {
        Ok(report) => {
            print_report(&report);
            ExitCode::SUCCESS
        }
        Err(category) => {
            sink.publish_failure(target.as_str(), category);
            eprintln!("PROVIDER BENCHMARK: FAIL ({})", category.as_str());
            ExitCode::FAILURE
        }
    }
}

fn parse_args() -> Result<Args, ()> {
    let mut values = env::args().skip(1);
    if values.next().as_deref() != Some("tts") {
        return Err(());
    }
    let mode = values
        .next()
        .as_deref()
        .and_then(TtsBenchmarkMode::parse)
        .ok_or(())?;
    let mut args = Args {
        mode,
        config: None,
        output: None,
        overwrite: false,
        warmup_runs: 1,
        runs: 5,
    };
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--config" => args.config = Some(values.next().ok_or(())?.into()),
            "--output" => args.output = Some(values.next().ok_or(())?.into()),
            "--warmup-runs" => {
                args.warmup_runs = values.next().ok_or(())?.parse().map_err(|_| ())?
            }
            "--runs" => args.runs = values.next().ok_or(())?.parse().map_err(|_| ())?,
            "--overwrite" => args.overwrite = true,
            _ => return Err(()),
        }
    }
    Ok(args)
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
    let prepared = prepare(
        target,
        &config_path,
        Workload::builtin_tts(),
        &compiled_provider_adapter_registry(),
    )?;
    let report = prepared
        .run(RunPolicy::new(args.warmup_runs, args.runs)?)
        .await?;
    sink.publish(&report)?;
    Ok(report)
}

fn print_report(report: &Report) {
    println!("PROVIDER BENCHMARK: PASS");
    println!("target: {}", report.target);
    println!("workload_version: {}", report.workload_version);
    println!("runs: {}", report.runs);
    let (processing_ms, rtf) = match &report.metrics {
        TargetMetrics::TtsProvider(metrics) => (&metrics.processing_ms, &metrics.rtf),
        TargetMetrics::TtsDelivery(metrics) => (&metrics.processing_ms, &metrics.rtf),
        _ => return,
    };
    if let Some(value) = processing_ms {
        println!("processing_ms median: {:.3}", value.median);
    }
    if let Some(value) = rtf {
        println!("rtf median: {:.6}", value.median);
    }
}
