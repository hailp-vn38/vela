//! Test doubles shared by unit tests and downstream crates (`test-support` feature).

#[cfg(feature = "test-support")]
pub use crate::sync::ScriptedRemote;
use crate::{EmbedError, EmbeddingProvider};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Embedder that returns a fixed vector, counts calls and can be told to fail.
pub struct FakeEmbedder {
    id: String,
    calls: AtomicUsize,
    failing: AtomicBool,
}

impl FakeEmbedder {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            calls: AtomicUsize::new(0),
            failing: AtomicBool::new(false),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    pub fn set_failing(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }
}

impl EmbeddingProvider for FakeEmbedder {
    fn id(&self) -> &str {
        &self.id
    }

    fn dimensions(&self) -> usize {
        4
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.failing.load(Ordering::SeqCst) {
            return Err(EmbedError::Failed("fake embedder failure".into()));
        }
        Ok(texts.iter().map(|_| vec![1.0, 0.0, 0.0, 0.0]).collect())
    }
}
