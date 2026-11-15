use crate::{
    config::RuntimeConfig,
    providers::{ProviderLoadError, factory_support::validate_threads},
};

pub(crate) trait SpeakerFactory: Send + Sync {
    fn adapter(&self) -> &'static str;
    fn build(
        &self,
        runtime: &RuntimeConfig,
    ) -> Result<Box<dyn super::SpeakerProvider>, ProviderLoadError>;
}

struct CampPlusFactory;
static CAMPPLUS_FACTORY: CampPlusFactory = CampPlusFactory;

impl SpeakerFactory for CampPlusFactory {
    fn adapter(&self) -> &'static str {
        "campplus_sherpa"
    }

    fn build(
        &self,
        runtime: &RuntimeConfig,
    ) -> Result<Box<dyn super::SpeakerProvider>, ProviderLoadError> {
        validate_threads(self.adapter(), runtime)?;
        super::build(runtime.onnx.threads_for(self.adapter()))
            .map_err(|_| ProviderLoadError::Initialize("CAM++ Speaker"))
    }
}

/// Qualification Speaker has no ONNX threads or model files.
#[cfg(feature = "qualification-providers")]
struct QualificationSpeakerFactory;
#[cfg(feature = "qualification-providers")]
static QUALIFICATION_SPEAKER_FACTORY: QualificationSpeakerFactory = QualificationSpeakerFactory;

#[cfg(feature = "qualification-providers")]
impl SpeakerFactory for QualificationSpeakerFactory {
    fn adapter(&self) -> &'static str {
        "qualification_speaker"
    }

    fn build(
        &self,
        _runtime: &RuntimeConfig,
    ) -> Result<Box<dyn super::SpeakerProvider>, ProviderLoadError> {
        super::qualification::build(1)
            .map_err(|_| ProviderLoadError::Initialize("Qualification Speaker"))
    }
}

pub(crate) fn factory(adapter: &str) -> Result<&'static dyn SpeakerFactory, ProviderLoadError> {
    if adapter == CAMPPLUS_FACTORY.adapter() {
        Ok(&CAMPPLUS_FACTORY)
    } else {
        #[cfg(feature = "qualification-providers")]
        if adapter == QUALIFICATION_SPEAKER_FACTORY.adapter() {
            return Ok(&QUALIFICATION_SPEAKER_FACTORY);
        }
        Err(ProviderLoadError::UnsupportedAdapter {
            kind: "Speaker",
            adapter: adapter.into(),
        })
    }
}
