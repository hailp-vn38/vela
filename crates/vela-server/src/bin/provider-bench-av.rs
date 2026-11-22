use std::{
    env, fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use vela_server::{
    benchmark::{
        AsrBenchmarkResult, AsrFeedMode, LlmBenchmarkResult, ReportSink, VadBenchmarkResult,
        run_asr_provider, run_llm_provider, run_vad_provider, summarize,
    },
    config::{AppConfig, BenchmarkTarget},
    providers::{
        compiled_provider_adapter_registry,
        llm::{ChatMessage, LlmRequest},
    },
};

#[derive(Deserialize)]
struct Workload {
    schema_version: u8,
    workload_version: String,
    items: Vec<WorkloadItem>,
}
#[derive(Deserialize)]
struct WorkloadItem {
    id: String,
    path: PathBuf,
}
struct Args {
    target: String,
    config: PathBuf,
    workload: PathBuf,
    feed: AsrFeedMode,
    warmup: usize,
    iterations: usize,
    output: Option<PathBuf>,
    overwrite: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = parse_args()?;
    let registry = compiled_provider_adapter_registry();
    match args.target.as_str() {
        "asr" => {
            let workload = load_workload(&args.workload)?;
            let audio = load_audio(&args.workload, &workload)?;
            run_asr(args, workload, audio, registry).await
        }
        "vad" => {
            let workload = load_workload(&args.workload)?;
            let audio = load_audio(&args.workload, &workload)?;
            run_vad(args, workload, audio, registry).await
        }
        "llm" => run_llm(args, registry).await,
        _ => anyhow::bail!("target must be asr, vad, or llm"),
    }
}

#[derive(Deserialize)]
struct LlmWorkload {
    schema_version: u8,
    workload_version: String,
    items: Vec<LlmWorkloadItem>,
}
#[derive(Deserialize)]
struct LlmWorkloadItem {
    id: String,
    messages: Vec<LlmWorkloadMessage>,
}
#[derive(Deserialize)]
struct LlmWorkloadMessage {
    role: String,
    content: String,
}

async fn run_llm(
    args: Args,
    registry: &vela_server::providers::ProviderAdapterRegistry,
) -> anyhow::Result<()> {
    let workload: LlmWorkload = serde_json::from_slice(&fs::read(&args.workload)?)?;
    if workload.schema_version != 1
        || workload.workload_version.trim().is_empty()
        || workload.items.is_empty()
    {
        anyhow::bail!("LLM workload must have schema_version=1, a version, and at least one item")
    }
    if workload
        .items
        .iter()
        .any(|item| item.id.trim().is_empty() || item.messages.is_empty())
    {
        anyhow::bail!("LLM workload item id and messages must not be empty")
    }
    let config = AppConfig::load_for_benchmark(&args.config, BenchmarkTarget::LlmProvider)?;
    let instance = &config.providers.llm.instances[&config.provider_defaults.llm];
    let factory = registry.llm_factory(instance.adapter())?;
    let provider = factory.build(
        instance,
        &vela_server::providers::ProviderBuildContext::isolated(),
    )?;
    for item in &workload.items {
        for _ in 0..args.warmup {
            let sample = run_llm_provider(provider.as_ref(), request_from_item(item)?)
                .await
                .map_err(|e| anyhow::anyhow!(e.as_str()))?;
            qualify_llm(&sample)?;
        }
    }
    let mut samples = Vec::new();
    for _ in 0..args.iterations {
        for item in &workload.items {
            let sample = run_llm_provider(provider.as_ref(), request_from_item(item)?)
                .await
                .map_err(|e| anyhow::anyhow!(e.as_str()))?;
            qualify_llm(&sample)?;
            samples.push(sample);
        }
    }
    let result = LlmBenchmarkResult {
        schema_version: 1,
        status: "passed",
        workload_version: workload.workload_version,
        warmup_runs: args.warmup,
        iterations: args.iterations,
        ttft_ms: summarize(samples.iter().filter_map(|sample| sample.ttft_ms)),
        total_ms: summarize(samples.iter().map(|sample| sample.total_ms))
            .expect("a successful benchmark has at least one measured sample"),
        text_delta_count: summarize(samples.iter().map(|sample| sample.text_delta_count as f64))
            .expect("a successful benchmark has at least one measured sample"),
        output_chars: summarize(samples.iter().map(|sample| sample.output_chars as f64))
            .expect("a successful benchmark has at least one measured sample"),
        tool_call_count: summarize(samples.iter().map(|sample| sample.tool_call_count as f64))
            .expect("a successful benchmark has at least one measured sample"),
        samples,
    };
    publish(&result, args.output.as_deref(), args.overwrite)
}

fn request_from_item(item: &LlmWorkloadItem) -> anyhow::Result<LlmRequest> {
    let messages = item
        .messages
        .iter()
        .map(|message| match message.role.as_str() {
            "system" => Ok(ChatMessage::System {
                content: message.content.clone(),
            }),
            "user" => Ok(ChatMessage::User {
                content: message.content.clone(),
            }),
            "assistant" => Ok(ChatMessage::AssistantText {
                content: message.content.clone(),
            }),
            _ => anyhow::bail!("LLM workload role must be system, user, or assistant"),
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    if messages.iter().any(|message| matches!(message, ChatMessage::System { content } | ChatMessage::User { content } | ChatMessage::AssistantText { content } if content.trim().is_empty())) {
        anyhow::bail!("LLM workload message content must not be empty")
    }
    Ok(LlmRequest {
        messages,
        tools: Vec::new(),

        usage_source: vela_server::providers::llm::UsageSource::Other,
    })
}

fn qualify_llm(sample: &vela_server::benchmark::LlmRunMetrics) -> anyhow::Result<()> {
    if sample.ttft_ms.is_none() {
        anyhow::bail!("LLM qualification failed: no non-empty text delta")
    }
    Ok(())
}

async fn run_asr(
    args: Args,
    workload: Workload,
    audio: Vec<(String, Vec<f32>)>,
    registry: &vela_server::providers::ProviderAdapterRegistry,
) -> anyhow::Result<()> {
    let config = AppConfig::load_for_benchmark(&args.config, BenchmarkTarget::AsrProvider)?;
    let instance = &config.providers.asr.instances[&config.provider_defaults.asr];
    let factory = registry.asr_factory(instance.adapter())?;
    let provider = factory.build(
        instance,
        &config.runtime,
        usize::try_from(config.audio.max_utterance_ms)? * 16,
    )?;
    for (_, samples) in &audio {
        for _ in 0..args.warmup {
            run_asr_provider(provider.as_ref(), samples, args.feed)
                .await
                .map_err(|e| anyhow::anyhow!(e.as_str()))?;
        }
    }
    let mut samples = Vec::new();
    for _ in 0..args.iterations {
        for (_, pcm) in &audio {
            samples.push(
                run_asr_provider(provider.as_ref(), pcm, args.feed)
                    .await
                    .map_err(|e| anyhow::anyhow!(e.as_str()))?,
            );
        }
    }
    if samples.iter().any(|sample| sample.final_text_chars == 0) {
        anyhow::bail!("ASR qualification failed: a final text was empty")
    }
    let result = AsrBenchmarkResult {
        schema_version: 1,
        status: "passed",
        workload_version: workload.workload_version,
        feed: args.feed,
        warmup_runs: args.warmup,
        iterations: args.iterations,
        session_open_ms: summarize(samples.iter().map(|s| s.session_open_ms))
            .expect("a successful benchmark has at least one measured sample"),
        first_partial_compute_ms: summarize(
            samples.iter().filter_map(|s| s.first_partial_compute_ms),
        ),
        first_partial_wall_ms: summarize(samples.iter().filter_map(|s| s.first_partial_wall_ms)),
        finish_ms: summarize(samples.iter().map(|s| s.finish_ms))
            .expect("a successful benchmark has at least one measured sample"),
        compute_total_ms: summarize(samples.iter().map(|s| s.compute_total_ms))
            .expect("a successful benchmark has at least one measured sample"),
        wall_total_ms: summarize(samples.iter().map(|s| s.wall_total_ms))
            .expect("a successful benchmark has at least one measured sample"),
        compute_rtf: summarize(
            samples
                .iter()
                .map(|s| s.compute_total_ms / s.audio_duration_ms),
        )
        .expect("a successful benchmark has at least one measured sample"),
        samples,
    };
    publish(&result, args.output.as_deref(), args.overwrite)
}

async fn run_vad(
    args: Args,
    workload: Workload,
    audio: Vec<(String, Vec<f32>)>,
    registry: &vela_server::providers::ProviderAdapterRegistry,
) -> anyhow::Result<()> {
    let config = AppConfig::load_for_benchmark(&args.config, BenchmarkTarget::VadProvider)?;
    let instance = &config.providers.vad.instances[&config.provider_defaults.vad];
    let factory = registry.vad_factory(instance.adapter())?;
    let provider = factory.build(instance, &config.runtime)?;
    for (_, samples) in &audio {
        for _ in 0..args.warmup {
            run_vad_provider(provider.as_ref(), samples)
                .await
                .map_err(|e| anyhow::anyhow!(e.as_str()))?;
        }
    }
    let mut samples = Vec::new();
    for _ in 0..args.iterations {
        for (_, pcm) in &audio {
            samples.push(
                run_vad_provider(provider.as_ref(), pcm)
                    .await
                    .map_err(|e| anyhow::anyhow!(e.as_str()))?,
            );
        }
    }
    let result = VadBenchmarkResult {
        schema_version: 1,
        status: "passed",
        workload_version: workload.workload_version,
        warmup_runs: args.warmup,
        iterations: args.iterations,
        session_open_ms: summarize(samples.iter().map(|s| s.session_open_ms))
            .expect("a successful benchmark has at least one measured sample"),
        frame_latency_us: summarize(
            samples
                .iter()
                .flat_map(|s| s.frame_latencies_us.iter().copied()),
        )
        .expect("a successful benchmark has at least one measured sample"),
        frames_per_second: summarize(samples.iter().map(|s| s.frames_per_second))
            .expect("a successful benchmark has at least one measured sample"),
        compute_rtf: summarize(samples.iter().map(|s| s.compute_rtf))
            .expect("a successful benchmark has at least one measured sample"),
        samples,
    };
    publish(&result, args.output.as_deref(), args.overwrite)
}

fn parse_args() -> anyhow::Result<Args> {
    let mut values = env::args().skip(1);
    let target = values.next().ok_or_else(usage)?;
    let mut args = Args {
        target,
        config: PathBuf::from("config.toml"),
        workload: PathBuf::new(),
        feed: AsrFeedMode::Burst,
        warmup: 1,
        iterations: 1,
        output: None,
        overwrite: false,
    };
    while let Some(flag) = values.next() {
        match flag.as_str() {
            "--config" => args.config = values.next().ok_or_else(usage)?.into(),
            "--workload" => args.workload = values.next().ok_or_else(usage)?.into(),
            "--feed" => {
                args.feed = match values.next().ok_or_else(usage)?.as_str() {
                    "burst" => AsrFeedMode::Burst,
                    "realtime" => AsrFeedMode::Realtime,
                    _ => return Err(usage()),
                }
            }
            "--warmup" => args.warmup = values.next().ok_or_else(usage)?.parse()?,
            "--iterations" => args.iterations = values.next().ok_or_else(usage)?.parse()?,
            "--output" => args.output = Some(values.next().ok_or_else(usage)?.into()),
            "--overwrite" => args.overwrite = true,
            _ => return Err(usage()),
        }
    }
    if args.workload.as_os_str().is_empty() || args.warmup == 0 || args.iterations == 0 {
        return Err(usage());
    }
    Ok(args)
}

fn usage() -> anyhow::Error {
    anyhow::anyhow!(
        "usage: provider-bench-av <asr|vad|llm> --workload <json> [--config <toml>] [--feed <burst|realtime>] [--warmup N] --iterations N [--output <json>]"
    )
}

fn load_workload(path: &Path) -> anyhow::Result<Workload> {
    let workload: Workload = serde_json::from_slice(&fs::read(path)?)?;
    if workload.schema_version != 1
        || workload.items.is_empty()
        || workload.workload_version.trim().is_empty()
    {
        anyhow::bail!("workload must have schema_version=1, a version, and at least one item")
    }
    Ok(workload)
}

fn load_audio(
    workload_path: &Path,
    workload: &Workload,
) -> anyhow::Result<Vec<(String, Vec<f32>)>> {
    workload
        .items
        .iter()
        .map(|item| {
            let path = workload_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(&item.path);
            Ok((item.id.clone(), read_canonical_wav(&path, &item.id)?))
        })
        .collect()
}

fn read_canonical_wav(path: &Path, item_id: &str) -> anyhow::Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|_| anyhow::anyhow!("workload item {item_id} is not a readable WAV"))?;
    let spec = reader.spec();
    if spec.channels != 1
        || spec.sample_rate != 16_000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        anyhow::bail!("workload item {item_id} must be PCM16 mono 16 kHz")
    }
    let samples = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| anyhow::anyhow!("workload item {item_id} contains invalid PCM"))?;
    if samples.is_empty() {
        anyhow::bail!("workload item {item_id} must not be empty")
    }
    Ok(samples
        .into_iter()
        .map(|sample| sample as f32 / i16::MAX as f32)
        .collect())
}

fn publish(
    value: &impl serde::Serialize,
    output: Option<&Path>,
    overwrite: bool,
) -> anyhow::Result<()> {
    ReportSink::new(output.map(Path::to_path_buf), overwrite)
        .publish(value)
        .map_err(|category| {
            anyhow::anyhow!("benchmark report output failed ({})", category.as_str())
        })?;
    if output.is_none() {
        println!("{}", serde_json::to_string_pretty(value)?);
    }
    Ok(())
}
