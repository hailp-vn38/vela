// Included by unit-test and integration-test modules with the TTS types in scope.
// Closures own their state; production providers always supply their own retained worker.
pub fn worker<F>(synthesize: F) -> Box<dyn TtsWorker>
where
    F: FnMut(
            &TtsSynthesisRequest,
            Option<&TtsDiagnosticRequest>,
            &std::sync::atomic::AtomicBool,
            &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError>
        + Send
        + 'static,
{
    Box::new(ClosureWorker(synthesize))
}

struct ClosureWorker<F>(F);
impl<F> TtsWorker for ClosureWorker<F>
where
    F: FnMut(
            &TtsSynthesisRequest,
            Option<&TtsDiagnosticRequest>,
            &std::sync::atomic::AtomicBool,
            &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
        ) -> Result<(), TtsError>
        + Send,
{
    fn synthesize(
        &mut self,
        request: &TtsSynthesisRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.synthesize_diagnostic_inner(request, None, cancelled, on_pcm)
    }

    fn synthesize_diagnostic(
        &mut self,
        request: &TtsSynthesisRequest,
        original: &TtsDiagnosticRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        self.synthesize_diagnostic_inner(request, Some(original), cancelled, on_pcm)
    }

    fn reset(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
}

impl<F> ClosureWorker<F>
where
    F: FnMut(
        &TtsSynthesisRequest,
        Option<&TtsDiagnosticRequest>,
        &std::sync::atomic::AtomicBool,
        &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError>,
{
    fn synthesize_diagnostic_inner(
        &mut self,
        request: &TtsSynthesisRequest,
        original: Option<&TtsDiagnosticRequest>,
        cancelled: &std::sync::atomic::AtomicBool,
        on_pcm: &mut dyn FnMut(PcmF32Mono) -> Result<(), TtsError>,
    ) -> Result<(), TtsError> {
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return Err(TtsError::Failed);
        }
        (self.0)(request, original, cancelled, &mut |pcm| {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                return Err(TtsError::Failed);
            }
            on_pcm(pcm)
        })
    }
}
