use std::{env, path::PathBuf, process::ExitCode};

use vela_server::benchmark::{
    AsrFeedMode, BenchmarkErrorCategory, Report, ReportSink, RunPolicy, Target, TargetMetrics,
    TtsBenchmarkMode, Workload, prepare,
};
use vela_server::providers::compiled_provider_adapter_registry;

const USAGE: &str = "Usage:\n  provider-bench tts provider|delivery [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]\n  provider-bench asr --workload P [--feed burst|realtime] [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]\n  provider-bench vad|llm --workload P [--config P] [--warmup-runs N] [--runs N] [--output P] [--overwrite]";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParsedTarget {
    TtsProvider,
    TtsDelivery,
    Asr,
    AsrRealtime,
    Vad,
    Llm,
}

impl ParsedTarget {
    fn target(self) -> Target {
        match self {
            Self::TtsProvider => Target::TtsProvider,
            Self::TtsDelivery => Target::TtsDelivery,
            Self::Asr => Target::Asr {
                feed: AsrFeedMode::Burst,
            },
            Self::AsrRealtime => Target::Asr {
                feed: AsrFeedMode::Realtime,
            },
            Self::Vad => Target::Vad,
            Self::Llm => Target::Llm,
        }
    }

    fn is_tts(self) -> bool {
        matches!(self, Self::TtsProvider | Self::TtsDelivery)
    }
}

struct Args {
    target: ParsedTarget,
    config: Option<PathBuf>,
    workload: Option<PathBuf>,
    output: Option<PathBuf>,
    overwrite: bool,
    warmup_runs: usize,
    runs: usize,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Ok(args) = parse_args_from(env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let target = args.target.target();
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
            Some(TtsBenchmarkMode::Provider) => ParsedTarget::TtsProvider,
            Some(TtsBenchmarkMode::Delivery) => ParsedTarget::TtsDelivery,
            None => return Err(()),
        },
        Some("asr") => ParsedTarget::Asr,
        Some("vad") => ParsedTarget::Vad,
        Some("llm") => ParsedTarget::Llm,
        _ => return Err(()),
    };
    let mut parsed = Args {
        target,
        config: None,
        workload: None,
        output: None,
        overwrite: false,
        warmup_runs: 1,
        runs: 5,
    };
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--config" => parsed.config = Some(next_path(&mut values)?),
            "--workload" => parsed.workload = Some(next_path(&mut values)?),
            "--output" => parsed.output = Some(next_path(&mut values)?),
            "--warmup-runs" => {
                parsed.warmup_runs = next_usize(&mut values)?;
            }
            "--runs" => parsed.runs = next_usize(&mut values)?,
            "--feed" => {
                let feed = values.next().ok_or(())?;
                parsed.target = match (parsed.target, feed.as_str()) {
                    (ParsedTarget::Asr | ParsedTarget::AsrRealtime, "burst") => ParsedTarget::Asr,
                    (ParsedTarget::Asr | ParsedTarget::AsrRealtime, "realtime") => {
                        ParsedTarget::AsrRealtime
                    }
                    _ => return Err(()),
                };
            }
            "--overwrite" => parsed.overwrite = true,
            _ => return Err(()),
        }
    }
    if parsed.target.is_tts() == parsed.workload.is_some() || parsed.runs == 0 {
        return Err(());
    }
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
    let report = prepared
        .run(RunPolicy::new(args.warmup_runs, args.runs)?)
        .await?;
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
mod cli_tests {
    use super::{ParsedTarget, parse_args_from};

    fn parse(args: &[&str]) -> Result<super::Args, ()> {
        parse_args_from(args.iter().copied().map(str::to_owned))
    }

    #[test]
    fn parses_each_target_with_shared_options() {
        for (args, expected) in [
            (&["tts", "provider"][..], ParsedTarget::TtsProvider),
            (&["tts", "delivery"][..], ParsedTarget::TtsDelivery),
            (&["asr", "--workload", "asr.json"][..], ParsedTarget::Asr),
            (&["vad", "--workload", "vad.json"][..], ParsedTarget::Vad),
            (&["llm", "--workload", "llm.json"][..], ParsedTarget::Llm),
        ] {
            assert_eq!(parse(args).unwrap().target, expected);
        }
        let args = parse(&[
            "asr",
            "--workload",
            "asr.json",
            "--feed",
            "realtime",
            "--warmup-runs",
            "0",
            "--runs",
            "7",
            "--config",
            "bench.toml",
            "--output",
            "out.json",
            "--overwrite",
        ])
        .unwrap();
        assert_eq!(args.warmup_runs, 0);
        assert_eq!(args.runs, 7);
        assert_eq!(
            args.config.as_deref(),
            Some(std::path::Path::new("bench.toml"))
        );
        assert_eq!(
            args.output.as_deref(),
            Some(std::path::Path::new("out.json"))
        );
        assert!(args.overwrite);
        assert_eq!(args.target, ParsedTarget::AsrRealtime);
    }

    #[test]
    fn rejects_invalid_target_options_and_zero_runs() {
        for args in [
            &["tts", "provider", "--workload", "tts.json"][..],
            &["asr"][..],
            &["vad", "--workload", "vad.json", "--feed", "burst"][..],
            &["llm", "--workload", "llm.json", "--unknown"][..],
            &["tts", "delivery", "--runs", "0"][..],
            &["asr", "--workload", "asr.json", "--feed", "invalid"][..],
        ] {
            assert!(parse(args).is_err(), "accepted invalid args: {args:?}");
        }
    }
}
