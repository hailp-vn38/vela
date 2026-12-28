//! The factory shared by the in-process Vietnamese ONNX voices. They differ only in config variant,
//! provider type and name, and each keeps its artifacts in its own `assets` module.

/// Defines `FACTORY` for a voice, in its own `factory` module.
macro_rules! onnx_tts_factory {
    ($adapter:literal, $label:literal, $variant:ident, $provider:ident) => {
        use std::sync::Arc;

        use crate::{
            config::{RuntimeConfig, TtsInstanceConfig},
            providers::{
                ProviderLoadError, TtsProvider,
                factory::TtsFactory,
                factory_support::{local_model_identity, resolve, validate_threads},
            },
        };

        pub(super) struct OnnxFactory;

        impl TtsFactory for OnnxFactory {
            fn adapter(&self) -> &'static str {
                $adapter
            }
            fn model_identity<'a>(
                &self,
                config: &'a TtsInstanceConfig,
            ) -> Result<Option<&'a str>, ProviderLoadError> {
                match config {
                    TtsInstanceConfig::$variant(_) => Ok(local_model_identity(self.adapter())),
                    _ => Err(ProviderLoadError::Configuration(
                        concat!($adapter, " factory received another adapter config").into(),
                    )),
                }
            }
            fn build(
                &self,
                config: &TtsInstanceConfig,
                runtime: &RuntimeConfig,
            ) -> Result<Arc<dyn TtsProvider>, ProviderLoadError> {
                let TtsInstanceConfig::$variant(options) = config else {
                    return Err(ProviderLoadError::Configuration(
                        concat!($adapter, " factory received another adapter config").into(),
                    ));
                };
                let mut options = options.clone();
                options.model = local_model_identity(self.adapter())
                    .expect("compiled local adapter")
                    .into();
                options.num_threads = runtime.onnx.threads_for(self.adapter());
                validate_threads(self.adapter(), runtime)?;
                if !options.valid_selection() {
                    return Err(ProviderLoadError::Configuration(
                        concat!($label, " requires vi-VN, a supported voice, positive threads, and speed_percent 50..=200").into(),
                    ));
                }
                let assets = resolve(super::assets::resolve_assets())?;
                Ok(Arc::new(
                    $provider::load(&options, runtime, assets)
                        .map_err(|error| ProviderLoadError::Provider(error.to_string()))?,
                ))
            }
        }

        pub(super) static FACTORY: OnnxFactory = OnnxFactory;
    };
}

pub(super) use onnx_tts_factory;
