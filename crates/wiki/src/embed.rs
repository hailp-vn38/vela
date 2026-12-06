//! Port for turning text into vectors, plus the built-in local adapter.

use crate::markdown::fold_vietnamese;
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EmbedError {
    #[error("Embedding failed: {0}")]
    Failed(String),
}

/// Turns texts into vectors. Changing `id` makes every stored vector stale.
pub trait EmbeddingProvider: Send + Sync {
    fn id(&self) -> &str;
    fn dimensions(&self) -> usize;
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError>;
    /// Whether nearby vectors mean related text. Hybrid search ignores vectors that do not.
    fn is_semantic(&self) -> bool {
        true
    }
}

/// Deterministic feature-hashing embedder (word uni/bigrams and char trigrams).
/// Needs no model download; the default when the builder gets no embedder.
#[derive(Debug, Clone)]
pub struct LocalNgramEmbedder {
    dimensions: usize,
}

impl Default for LocalNgramEmbedder {
    fn default() -> Self {
        Self { dimensions: 256 }
    }
}

impl LocalNgramEmbedder {
    pub fn new(dimensions: usize) -> Self {
        Self {
            dimensions: dimensions.max(32),
        }
    }

    fn accumulate(&self, vector: &mut [f32], token: &str, weight: f32) {
        let hash = Sha256::digest(token.as_bytes());
        let index = u32::from_le_bytes([hash[0], hash[1], hash[2], hash[3]]) as usize;
        let sign = if hash[4] & 1 == 0 { 1.0 } else { -1.0 };
        vector[index % self.dimensions] += sign * weight;
    }

    fn vector(&self, text: &str) -> Vec<f32> {
        let mut vector = vec![0.0f32; self.dimensions];
        let lower = text.to_lowercase();
        let words: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.chars().count() >= 2)
            .collect();
        for (i, word) in words.iter().enumerate() {
            self.accumulate(&mut vector, word, 2.0);
            let folded: String = word.chars().map(fold_vietnamese).collect();
            if folded != *word {
                self.accumulate(&mut vector, &folded, 1.5);
            }
            if let Some(next) = words.get(i + 1) {
                self.accumulate(&mut vector, &format!("{word}_{next}"), 1.5);
            }
            let chars: Vec<char> = word.chars().collect();
            for window in chars.windows(3) {
                self.accumulate(&mut vector, &window.iter().collect::<String>(), 0.5);
            }
        }
        let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > f32::EPSILON {
            vector.iter_mut().for_each(|v| *v /= norm);
        }
        vector
    }
}

impl EmbeddingProvider for LocalNgramEmbedder {
    fn id(&self) -> &str {
        "local-ngram-hash"
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        Ok(texts.iter().map(|text| self.vector(text)).collect())
    }

    /// Hashed n-grams overlap on spelling, not meaning.
    fn is_semantic(&self) -> bool {
        false
    }
}
