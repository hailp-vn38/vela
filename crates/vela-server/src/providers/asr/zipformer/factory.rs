use std::sync::Arc;

use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};

pub(super) struct ZipformerSherpaFactory;

use crate::{
    config::{AsrInstanceConfig, RuntimeConfig},
    providers::{
        AsrProvider, ProviderLoadError,
        asr::{ZipformerAsrProvider, zipformer},
        factory::AsrFactory,
        factory_support::{local_model_identity, path, resolve, validate_threads},
    },
};

impl AsrFactory for ZipformerSherpaFactory {
    fn adapter(&self) -> &'static str {
        "zipformer_sherpa"
    }

    fn model_identity<'a>(
        &self,
        config: &'a AsrInstanceConfig,
    ) -> Result<&'a str, ProviderLoadError> {
        match config {
            AsrInstanceConfig::ZipformerSherpa(_) => {
                Ok(local_model_identity(self.adapter()).expect("compiled local adapter"))
            }
            _ => Err(ProviderLoadError::Configuration(
                "zipformer_sherpa factory received another adapter config".into(),
            )),
        }
    }

    fn build(
        &self,
        config: &AsrInstanceConfig,
        runtime: &RuntimeConfig,
        _: usize,
    ) -> Result<Arc<dyn AsrProvider>, ProviderLoadError> {
        validate_threads(self.adapter(), runtime)?;
        let AsrInstanceConfig::ZipformerSherpa(options) = config else {
            return Err(ProviderLoadError::Configuration(
                "zipformer_sherpa factory received another adapter config".into(),
            ));
        };
        let assets = resolve(zipformer::assets::resolve_assets())?;
        let mut recognizer_config = OnlineRecognizerConfig::default();
        recognizer_config.model_config.transducer.encoder = Some(path(&assets.encoder));
        recognizer_config.model_config.transducer.decoder = Some(path(&assets.decoder));
        recognizer_config.model_config.transducer.joiner = Some(path(&assets.joiner));
        recognizer_config.model_config.tokens = Some(path(&assets.tokens));
        recognizer_config.model_config.num_threads = runtime.onnx.threads_for(self.adapter());
        recognizer_config.model_config.provider = Some("cpu".into());
        recognizer_config.decoding_method = Some(options.decoding_method.as_str().into());
        recognizer_config.enable_endpoint = false;
        let recognizer = Arc::new(
            OnlineRecognizer::create(&recognizer_config)
                .ok_or(ProviderLoadError::Initialize("Zipformer ASR"))?,
        );
        drop(recognizer.create_stream());
        Ok(Arc::new(ZipformerAsrProvider { recognizer }))
    }
}

pub(super) static FACTORY: ZipformerSherpaFactory = ZipformerSherpaFactory;
