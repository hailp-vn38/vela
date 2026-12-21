use crate::{
    audio::VadSegmenterConfig,
    config::VadInstanceConfig,
    providers::{ProviderCatalog, RuntimeCatalog},
};

/// One millisecond of VAD timing is exactly 16 samples at the 16 kHz capture rate, so the
/// a database provider describes segmentation in milliseconds.
pub(crate) fn vad_timing(instance: &VadInstanceConfig) -> (VadSegmenterConfig, u64) {
    #[allow(irrefutable_let_patterns)] // Qualification builds add another VAD variant.
    let VadInstanceConfig::SileroOnnx(config) = instance else {
        return (
            VadSegmenterConfig {
                speech_threshold: 0.5,
                exit_threshold: 0.35,
                min_speech_samples: 512,
                end_silence_samples: 512,
            },
            0,
        );
    };
    (
        VadSegmenterConfig {
            speech_threshold: config.speech_threshold,
            exit_threshold: config.exit_threshold,
            min_speech_samples: config.min_speech_ms * 16,
            end_silence_samples: config.end_silence_ms * 16,
        },
        config.pre_roll_ms * 16,
    )
}

#[derive(Default)]
pub struct LoadedProviders {
    pub providers: ProviderCatalog,
    pub runtimes: RuntimeCatalog,
}

impl LoadedProviders {
    /// A database instance key that the deployment already loaded can never be resolved
    /// unambiguously, so the plan rejects it before any credential is resolved.
    pub(crate) fn has_loaded_key(&self, kind: &str, key: &str) -> bool {
        match kind {
            "vad" => self.runtimes.vad.contains_key(key),
            "asr" => self.runtimes.asr.contains_key(key),
            "llm" => self.runtimes.llm.contains_key(key),
            "tts" => self.runtimes.tts.contains_key(key),
            _ => false,
        }
    }
}

impl LoadedProviders {
    /// Database instance keys must never replace a deployment-selected instance.  Ticket 07 can
    /// resolve DB bindings only when this startup snapshot has an unambiguous runtime.
    pub(crate) fn extend_database_without_collisions(&mut self, other: Self) -> Vec<String> {
        let mut collisions = Vec::new();
        for (key, provider) in other.providers.vad {
            if self.providers.vad.contains_key(&key) {
                collisions.push(key);
            } else {
                let loaded = other.runtimes.vad[&key].clone();
                self.providers.vad.insert(key.clone(), provider);
                self.runtimes.vad.insert(key, loaded);
            }
        }
        for (key, provider) in other.providers.asr {
            if self.providers.asr.contains_key(&key) {
                collisions.push(key);
            } else {
                let runtime = other.runtimes.asr[&key].clone();
                self.providers.asr.insert(key.clone(), provider);
                self.runtimes.asr.insert(key, runtime);
            }
        }
        for (key, provider) in other.providers.llm {
            if self.providers.llm.contains_key(&key) {
                collisions.push(key);
            } else {
                let runtime = other.runtimes.llm[&key].clone();
                self.providers.llm.insert(key.clone(), provider);
                self.runtimes.llm.insert(key, runtime);
            }
        }
        for (key, provider) in other.providers.tts {
            if self.providers.tts.contains_key(&key) {
                collisions.push(key);
            } else {
                let runtime = other.runtimes.tts[&key].clone();
                self.providers.tts.insert(key.clone(), provider);
                self.runtimes.tts.insert(key, runtime);
            }
        }
        collisions
    }
}
