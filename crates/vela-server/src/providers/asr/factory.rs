use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig,
    OfflineTransducerModelConfig,
};

use crate::{
    config::{GipformerSherpaOfflineConfig, SenseVoiceSherpaOfflineConfig},
    providers::{
        ProviderLoadError,
        asr::{gipformer, sensevoice},
        factory_support::path,
    },
};

pub(crate) fn build_gipformer_recognizer(
    options: &GipformerSherpaOfflineConfig,
    assets: &gipformer::assets::GipformerAssets,
) -> Result<OfflineRecognizer, ProviderLoadError> {
    if options.language != "vi-VN" || !(1..=10_000).contains(&options.max_active_paths) {
        return Err(ProviderLoadError::Configuration(
            "Gipformer requires vi-VN and max_active_paths in 1..=10000".into(),
        ));
    }
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.transducer = OfflineTransducerModelConfig {
        encoder: Some(path(&assets.encoder)),
        decoder: Some(path(&assets.decoder)),
        joiner: Some(path(&assets.joiner)),
    };
    config.model_config.tokens = Some(path(&assets.tokens));
    config.model_config.num_threads = options.num_threads;
    config.model_config.provider = Some("cpu".into());
    config.model_config.model_type = Some("transducer".into());
    config.feat_config.sample_rate = 16_000;
    config.feat_config.feature_dim = 80;
    config.decoding_method = Some(options.decoding_method.as_str().into());
    config.max_active_paths = options.max_active_paths;
    OfflineRecognizer::create(&config).ok_or(ProviderLoadError::Initialize("Gipformer ASR"))
}

pub(crate) fn build_sensevoice_recognizer(
    options: &SenseVoiceSherpaOfflineConfig,
    assets: &sensevoice::assets::SenseVoiceAssets,
) -> Result<OfflineRecognizer, ProviderLoadError> {
    if !sensevoice::config::valid_language(&options.language) {
        return Err(ProviderLoadError::Configuration(
            "SenseVoice requires language in auto, en, zh, ja, ko, or yue".into(),
        ));
    }
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.sense_voice = OfflineSenseVoiceModelConfig {
        model: Some(path(&assets.model)),
        language: Some(options.language.clone()),
        use_itn: options.use_itn,
    };
    config.model_config.tokens = Some(path(&assets.tokens));
    config.model_config.num_threads = options.num_threads;
    config.model_config.provider = Some("cpu".into());
    config.feat_config.sample_rate = 16_000;
    config.feat_config.feature_dim = 80;
    OfflineRecognizer::create(&config).ok_or(ProviderLoadError::Initialize("SenseVoice ASR"))
}
