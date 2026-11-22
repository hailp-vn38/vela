use std::{env, path::PathBuf, process::ExitCode, time::Instant};

use vela_server::{
    benchmark::{
        BenchmarkErrorCategory, ReportSink, TtsBenchmarkMode, TtsBenchmarkResult, run_tts_benchmark,
    },
    config::{AppConfig, BenchmarkTarget},
    providers::{TtsSelection, compiled_provider_adapter_registry},
};

#[derive(Clone, Debug)]
struct Args {
    mode: TtsBenchmarkMode,
    config: Option<PathBuf>,
    output: Option<PathBuf>,
    overwrite: bool,
    warmup_runs: usize,
    runs: usize,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(()) => return ExitCode::FAILURE,
    };
    let output = args.output.clone();
    let overwrite = args.overwrite;
    let sink = ReportSink::new(output, overwrite);
    match run(args, &sink).await {
        Ok(report) => {
            print_report(&report);
            ExitCode::SUCCESS
        }
        Err(category) => {
            sink.publish_failure(category);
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
    let Some(mode) = values.next().as_deref().and_then(TtsBenchmarkMode::parse) else {
        return Err(());
    };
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

async fn run(args: Args, sink: &ReportSink) -> Result<TtsBenchmarkResult, BenchmarkErrorCategory> {
    let overall_started = Instant::now();
    let config_path = args.config.unwrap_or_else(|| {
        vela_server::config::env_var("VELA_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("config.toml"))
    });
    let target = match args.mode {
        TtsBenchmarkMode::Provider => BenchmarkTarget::TtsProvider,
        TtsBenchmarkMode::Delivery => BenchmarkTarget::TtsDelivery,
    };
    let config = AppConfig::load_for_benchmark(&config_path, target)
        .map_err(|_| BenchmarkErrorCategory::Config)?;
    let registry = compiled_provider_adapter_registry();
    let instance = &config.providers.tts.instances[&config.provider_defaults.tts];
    let binding = match instance {
        vela_server::config::TtsInstanceConfig::ZeroTtsOnnx(configuration) => TtsSelection::Voice {
            voice: configuration.voice.clone(),
            language: configuration.language.clone(),
        },
        vela_server::config::TtsInstanceConfig::Vieneu(configuration) => TtsSelection::Voice {
            voice: configuration.voice.clone(),
            language: configuration.language.clone(),
        },
        vela_server::config::TtsInstanceConfig::KokoroViLiteOnnx(configuration) => {
            TtsSelection::Voice {
                voice: configuration.voice.clone(),
                language: configuration.language.clone(),
            }
        }
        vela_server::config::TtsInstanceConfig::VifastttsOnnx(configuration) => {
            TtsSelection::Voice {
                voice: configuration.voice.clone(),
                language: configuration.language.clone(),
            }
        }
        _ => TtsSelection::Default,
    };
    let factory = registry
        .tts_factory(instance.adapter())
        .map_err(|_| BenchmarkErrorCategory::Config)?;
    let model_identity = factory
        .model_identity(instance)
        .map_err(|_| BenchmarkErrorCategory::Config)?;
    // Model-free adapters are a no-op; local providers install declared files before they build.
    let preparation_started = Instant::now();
    vela_server::providers::assets::prepare_models(factory.adapter())
        .map_err(|_| BenchmarkErrorCategory::ModelPreparation)?;
    let model_preparation_ms = elapsed_ms(preparation_started);
    let build_started = Instant::now();
    let provider = factory
        .build(instance, &config.runtime)
        .map_err(|_| BenchmarkErrorCategory::ProviderBuild)?;
    let provider_build_and_readiness_ms = elapsed_ms(build_started);
    let worker_open_started = Instant::now();
    let mut worker = provider
        .open_worker()
        .map_err(|_| BenchmarkErrorCategory::ProviderBuild)?;
    let worker_open_ms = elapsed_ms(worker_open_started);
    let mut report = run_tts_benchmark(
        worker.as_mut(),
        &binding,
        args.mode,
        args.warmup_runs,
        args.runs,
    )
    .await?;
    report.adapter = Some(factory.adapter().into());
    report.model_identity = model_identity.map(str::to_owned);
    report.model_preparation_ms = Some(model_preparation_ms);
    report.provider_build_and_readiness_ms = Some(provider_build_and_readiness_ms);
    report.worker_open_ms = Some(worker_open_ms);
    report.overall_elapsed_ms = Some(elapsed_ms(overall_started));
    sink.publish(&report)?;
    Ok(report)
}

fn print_report(report: &TtsBenchmarkResult) {
    println!("PROVIDER BENCHMARK: PASS");
    println!("mode: {:?}", report.mode);
    println!("workload_version: {}", report.workload_version);
    println!("runs: {}", report.runs);
    println!("processing_ms median: {:.3}", report.processing_ms.median);
    println!("rtf median: {:.6}", report.rtf.median);
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.0
}
