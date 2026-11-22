use std::{env, path::PathBuf, process::ExitCode};

use vela_server::benchmark::{
    AsrFeedMode, BenchmarkErrorCategory, ReportSink, RunPolicy, Target, Workload, prepare,
};
use vela_server::providers::compiled_provider_adapter_registry;

struct Args {
    target: Target,
    config: PathBuf,
    workload: PathBuf,
    warmup: usize,
    runs: usize,
    output: Option<PathBuf>,
    overwrite: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Ok(args) = parse_args() else {
        eprintln!(
            "usage: provider-bench-av <asr|vad|llm> --workload <json> [--config <toml>] [--feed <burst|realtime>] [--warmup N] --iterations N [--output <json>]"
        );
        return ExitCode::from(2);
    };
    let print_json = args.output.is_none();
    let sink = ReportSink::new(args.output.clone(), args.overwrite);
    match run(args, &sink).await {
        Ok(report) => {
            if print_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("report serializes")
                );
            }
            ExitCode::SUCCESS
        }
        Err((target, category)) => {
            sink.publish_failure(target.as_str(), category);
            eprintln!("PROVIDER BENCHMARK: FAIL ({})", category.as_str());
            ExitCode::FAILURE
        }
    }
}

fn parse_args() -> Result<Args, ()> {
    let mut values = env::args().skip(1);
    let target = match values.next().as_deref() {
        Some("asr") => Target::Asr {
            feed: AsrFeedMode::Burst,
        },
        Some("vad") => Target::Vad,
        Some("llm") => Target::Llm,
        _ => return Err(()),
    };
    let config = vela_server::config::env_var("VELA_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("config.toml"));
    let mut args = Args {
        target,
        config,
        workload: PathBuf::new(),
        warmup: 1,
        runs: 1,
        output: None,
        overwrite: false,
    };
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--config" => args.config = values.next().ok_or(())?.into(),
            "--workload" => args.workload = values.next().ok_or(())?.into(),
            "--feed" => {
                let feed = match values.next().ok_or(())?.as_str() {
                    "burst" => AsrFeedMode::Burst,
                    "realtime" => AsrFeedMode::Realtime,
                    _ => return Err(()),
                };
                if matches!(args.target, Target::Asr { .. }) {
                    args.target = Target::Asr { feed };
                }
            }
            "--warmup" => args.warmup = values.next().ok_or(())?.parse().map_err(|_| ())?,
            "--iterations" => args.runs = values.next().ok_or(())?.parse().map_err(|_| ())?,
            "--output" => args.output = Some(values.next().ok_or(())?.into()),
            "--overwrite" => args.overwrite = true,
            _ => return Err(()),
        }
    }
    if args.workload.as_os_str().is_empty() || args.warmup == 0 || args.runs == 0 {
        return Err(());
    }
    Ok(args)
}

async fn run(
    args: Args,
    sink: &ReportSink,
) -> Result<vela_server::benchmark::Report, (Target, BenchmarkErrorCategory)> {
    let target = args.target;
    let workload = Workload::load(target, &args.workload).map_err(|error| (target, error))?;
    let prepared = prepare(
        target,
        &args.config,
        workload,
        &compiled_provider_adapter_registry(),
    )
    .map_err(|error| (target, error))?;
    let report = prepared
        .run(RunPolicy::new(args.warmup, args.runs).map_err(|error| (target, error))?)
        .await
        .map_err(|error| (target, error))?;
    sink.publish(&report).map_err(|error| (target, error))?;
    Ok(report)
}
