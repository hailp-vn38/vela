use std::{path::Path, sync::Arc, time::Instant};

use crate::{
    config::{AppConfig, BenchmarkTarget, TtsInstanceConfig},
    providers::{
        AsrProvider, LlmProvider, ProviderAdapterRegistry, ProviderBuildContext, TtsSelection,
        TtsWorker, VadProvider, assets::prepare_models,
    },
};

use super::{
    AsrFeedMode, BenchmarkErrorCategory as Category, RunPolicy,
    probe::{Probe, TargetMetrics, asr::AsrProbe, llm::LlmProbe, tts::TtsProbe, vad::VadProbe},
    report::{ColdMetrics, REPORT_SCHEMA_VERSION, Report, TtsBenchmarkMode},
    run::run,
    workload::{Workload, WorkloadItem},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    TtsProvider,
    TtsDelivery,
    Asr { feed: AsrFeedMode },
    Vad,
    Llm,
}

impl Target {
    pub fn is_tts(self) -> bool {
        matches!(self, Self::TtsProvider | Self::TtsDelivery)
    }

    pub fn config_target(self) -> BenchmarkTarget {
        match self {
            Self::TtsProvider => BenchmarkTarget::TtsProvider,
            Self::TtsDelivery => BenchmarkTarget::TtsDelivery,
            Self::Asr { .. } => BenchmarkTarget::AsrProvider,
            Self::Vad => BenchmarkTarget::VadProvider,
            Self::Llm => BenchmarkTarget::LlmProvider,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TtsProvider => "tts_provider",
            Self::TtsDelivery => "tts_delivery",
            Self::Asr { .. } => "asr",
            Self::Vad => "vad",
            Self::Llm => "llm",
        }
    }
}

enum PreparedProbe {
    Tts {
        worker: Box<dyn TtsWorker>,
        selection: TtsSelection,
        mode: TtsBenchmarkMode,
    },
    Asr {
        provider: Arc<dyn AsrProvider>,
        feed: AsrFeedMode,
    },
    Vad {
        provider: Arc<dyn VadProvider>,
    },
    Llm {
        provider: Arc<dyn LlmProvider>,
    },
}

pub struct PreparedBenchmark {
    target: Target,
    workload: Workload,
    probe: PreparedProbe,
    adapter: String,
    model_identity: Option<String>,
    cold: ColdMetrics,
    started: Instant,
}

pub fn prepare(
    target: Target,
    config_path: &Path,
    workload: Workload,
    registry: &ProviderAdapterRegistry,
) -> Result<PreparedBenchmark, Category> {
    let started = Instant::now();
    if !workload.matches_target(target) {
        return Err(Category::Config);
    }
    if workload.items.is_empty() {
        return Err(Category::Workload);
    }
    let (config, declared) = AppConfig::load_for_benchmark(config_path, target.config_target())
        .map_err(|_| Category::Config)?;

    match target {
        Target::TtsProvider | Target::TtsDelivery => {
            let instance = declared
                .providers
                .tts
                .instances
                .get(&declared.provider_defaults.tts)
                .ok_or(Category::Config)?;
            let factory = registry
                .tts_factory(instance.adapter())
                .map_err(|_| Category::Config)?;
            let model_identity = factory
                .model_identity(instance)
                .map_err(|_| Category::Config)?
                .map(str::to_owned);
            let selection = tts_selection(instance);
            let model_preparation_ms = prepare_models_timed(factory.adapter())?;
            let (provider, provider_build_and_readiness_ms) = timed(|| {
                factory
                    .build(instance, &config.runtime)
                    .map_err(|_| Category::ProviderBuild)
            })?;
            let worker_open_started = Instant::now();
            let worker = provider
                .open_worker()
                .map_err(|_| Category::ProviderBuild)?;
            let worker_open_ms = Some(elapsed_ms(worker_open_started));
            Ok(PreparedBenchmark {
                target,
                workload,
                probe: PreparedProbe::Tts {
                    worker,
                    selection,
                    mode: if target == Target::TtsProvider {
                        TtsBenchmarkMode::Provider
                    } else {
                        TtsBenchmarkMode::Delivery
                    },
                },
                adapter: factory.adapter().into(),
                model_identity,
                cold: ColdMetrics {
                    model_preparation_ms,
                    provider_build_and_readiness_ms,
                    worker_open_ms,
                },
                started,
            })
        }
        Target::Asr { feed } => {
            let instance = declared
                .providers
                .asr
                .instances
                .get(&declared.provider_defaults.asr)
                .ok_or(Category::Config)?;
            let factory = registry
                .asr_factory(instance.adapter())
                .map_err(|_| Category::Config)?;
            let model_identity = optional_identity(
                factory.adapter(),
                "qualification_asr",
                factory.model_identity(instance),
            )?;
            let model_preparation_ms = prepare_models_timed(factory.adapter())?;
            let (provider, provider_build_and_readiness_ms) = timed(|| {
                let max_buffered_samples = usize::try_from(config.audio.max_utterance_ms)
                    .map_err(|_| Category::Config)?
                    .checked_mul(16)
                    .ok_or(Category::Config)?;
                factory
                    .build(instance, &config.runtime, max_buffered_samples)
                    .map_err(|_| Category::ProviderBuild)
            })?;
            Ok(PreparedBenchmark {
                target,
                workload,
                probe: PreparedProbe::Asr { provider, feed },
                adapter: factory.adapter().into(),
                model_identity,
                cold: ColdMetrics {
                    model_preparation_ms,
                    provider_build_and_readiness_ms,
                    worker_open_ms: None,
                },
                started,
            })
        }
        Target::Vad => {
            let instance = declared
                .providers
                .vad
                .instances
                .get(&declared.provider_defaults.vad)
                .ok_or(Category::Config)?;
            let factory = registry
                .vad_factory(instance.adapter())
                .map_err(|_| Category::Config)?;
            let model_identity = optional_identity(
                factory.adapter(),
                "qualification_vad",
                factory.model_identity(instance),
            )?;
            let model_preparation_ms = prepare_models_timed(factory.adapter())?;
            let (provider, provider_build_and_readiness_ms) = timed(|| {
                factory
                    .build(instance, &config.runtime)
                    .map_err(|_| Category::ProviderBuild)
            })?;
            Ok(PreparedBenchmark {
                target,
                workload,
                probe: PreparedProbe::Vad { provider },
                adapter: factory.adapter().into(),
                model_identity,
                cold: ColdMetrics {
                    model_preparation_ms,
                    provider_build_and_readiness_ms,
                    worker_open_ms: None,
                },
                started,
            })
        }
        Target::Llm => {
            let instance = declared
                .providers
                .llm
                .instances
                .get(&declared.provider_defaults.llm)
                .ok_or(Category::Config)?;
            let factory = registry
                .llm_factory(instance.adapter())
                .map_err(|_| Category::Config)?;
            let model_identity = match instance {
                crate::config::LlmInstanceConfig::Openai(config) => Some(config.model.clone()),
                crate::config::LlmInstanceConfig::OpenCodeFree(config) => {
                    Some(config.model.clone())
                }
                #[cfg(feature = "qualification-providers")]
                crate::config::LlmInstanceConfig::QualificationLlm(_) => None,
            };
            let model_preparation_ms = prepare_models_timed(factory.adapter())?;
            let (provider, provider_build_and_readiness_ms) = timed(|| {
                factory
                    .build(instance, &ProviderBuildContext::isolated())
                    .map_err(|_| Category::ProviderBuild)
            })?;
            Ok(PreparedBenchmark {
                target,
                workload,
                probe: PreparedProbe::Llm { provider },
                adapter: factory.adapter().into(),
                model_identity,
                cold: ColdMetrics {
                    model_preparation_ms,
                    provider_build_and_readiness_ms,
                    worker_open_ms: None,
                },
                started,
            })
        }
    }
}

impl PreparedBenchmark {
    pub async fn run(self, policy: RunPolicy) -> Result<Report, Category> {
        let items = &self.workload.items;
        let (samples, metrics) = match self.probe {
            PreparedProbe::Tts {
                mut worker,
                selection,
                mode,
            } => {
                let probe = TtsProbe {
                    worker: worker.as_mut(),
                    selection,
                    mode,
                };
                let result = run_probe(probe, items, policy).await;
                super::probe::off_runtime(move || drop(worker));
                result?
            }
            PreparedProbe::Asr { provider, feed } => {
                let probe = AsrProbe {
                    provider: provider.as_ref(),
                    feed,
                };
                let result = run_probe(probe, items, policy).await;
                super::probe::off_runtime(move || drop(provider));
                result?
            }
            PreparedProbe::Vad { provider } => {
                let probe = VadProbe {
                    provider: provider.as_ref(),
                };
                run_probe(probe, items, policy).await?
            }
            PreparedProbe::Llm { provider } => {
                let probe = LlmProbe {
                    provider: provider.as_ref(),
                };
                run_probe(probe, items, policy).await?
            }
        };
        Ok(Report {
            schema_version: REPORT_SCHEMA_VERSION,
            status: "passed",
            target: self.target.as_str().into(),
            workload_version: self.workload.version,
            adapter: self.adapter,
            model_identity: self.model_identity,
            warmup_runs: policy.warmup_runs,
            runs: policy.runs,
            cold: self.cold,
            metrics,
            samples,
            overall_elapsed_ms: elapsed_ms(self.started),
        })
    }
}

async fn run_probe<P: Probe>(
    mut probe: P,
    items: &[WorkloadItem],
    policy: RunPolicy,
) -> Result<(Vec<serde_json::Value>, TargetMetrics), Category> {
    let result = run(&mut probe, items, policy).await?;
    Ok((serialize_samples(result.samples)?, result.metrics))
}

fn serialize_samples<T: serde::Serialize>(
    samples: Vec<super::probe::Sample<T>>,
) -> Result<Vec<serde_json::Value>, Category> {
    samples
        .into_iter()
        .map(|sample| serde_json::to_value(sample).map_err(|_| Category::OutputIo))
        .collect()
}

fn tts_selection(instance: &TtsInstanceConfig) -> TtsSelection {
    match instance {
        TtsInstanceConfig::ZeroTtsOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::Vieneu(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::KokoroViLiteOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::VifastttsOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        TtsInstanceConfig::BambuOnnx(config) => TtsSelection::Voice {
            voice: config.voice.clone(),
            language: config.language.clone(),
        },
        _ => TtsSelection::Default,
    }
}

/// Model identity is required unless the adapter is the qualification stub.
fn optional_identity(
    adapter: &str,
    qualification_adapter: &str,
    result: Result<&str, crate::providers::ProviderLoadError>,
) -> Result<Option<String>, Category> {
    match result {
        Ok(identity) => Ok(Some(identity.to_owned())),
        Err(_) if adapter == qualification_adapter => Ok(None),
        Err(_) => Err(Category::Config),
    }
}

fn elapsed_ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1_000.0
}

fn prepare_models_timed(adapter: &str) -> Result<f64, Category> {
    timed(|| prepare_models(adapter).map_err(|_| Category::ModelPreparation))
        .map(|(_, elapsed)| elapsed)
}

fn timed<T>(operation: impl FnOnce() -> Result<T, Category>) -> Result<(T, f64), Category> {
    let started = Instant::now();
    let value = operation()?;
    Ok((value, elapsed_ms(started)))
}
