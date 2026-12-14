//! Embedding chunks that have no vector yet.

use super::Index;
use super::schema::encode_f32_blob;
use crate::WikiError;
use rusqlite::params;

struct Pending {
    doc_id: i64,
    content_hash: String,
    chunks: Vec<(i64, String)>,
}

impl Index {
    /// Embed chunks of documents flagged `needs_embedding`; returns how many
    /// documents got vectors. A changed embedder id first marks all vectors stale.
    pub(crate) fn embed_pending(&self) -> Result<usize, WikiError> {
        let pending = self.take_pending()?;
        let mut done = 0;
        for item in pending {
            if item.chunks.is_empty() {
                self.finish(&item, &[])?;
                done += 1;
                continue;
            }
            let texts: Vec<String> = item.chunks.iter().map(|(_, text)| text.clone()).collect();
            let vectors = self.embedder().embed(&texts)?;
            if vectors.len() != texts.len() {
                return Err(WikiError::Embed(
                    "embedder returned wrong vector count".into(),
                ));
            }
            self.finish(&item, &vectors)?;
            done += 1;
        }
        Ok(done)
    }

    fn take_pending(&self) -> Result<Vec<Pending>, WikiError> {
        let conn = self.conn()?;
        let current = self.embedder().id();
        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'embedder_id'",
                [],
                |r| r.get(0),
            )
            .ok();
        if stored.as_deref() != Some(current) {
            conn.execute("DELETE FROM chunk_vectors", [])?;
            conn.execute(
                &format!(
                    "UPDATE documents SET needs_embedding = 1 WHERE rel_path NOT IN {}",
                    super::store::system_pages_sql()
                ),
                [],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('embedder_id', ?1)",
                [current],
            )?;
        }
        let mut docs = conn.prepare(
            "SELECT id, content_hash FROM documents WHERE needs_embedding = 1 ORDER BY id",
        )?;
        let docs: Vec<(i64, String)> = docs
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut chunks = conn.prepare(
            "SELECT id, formatted_text FROM content_chunks WHERE document_id = ?1 ORDER BY seq",
        )?;
        docs.into_iter()
            .map(|(doc_id, content_hash)| {
                let chunks = chunks
                    .query_map([doc_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                Ok(Pending {
                    doc_id,
                    content_hash,
                    chunks,
                })
            })
            .collect()
    }

    /// Store vectors unless the document changed while the embedder ran.
    fn finish(&self, item: &Pending, vectors: &[Vec<f32>]) -> Result<(), WikiError> {
        let conn = self.conn()?;
        let hash: Option<String> = conn
            .query_row(
                "SELECT content_hash FROM documents WHERE id = ?1",
                [item.doc_id],
                |row| row.get(0),
            )
            .ok();
        if hash.as_deref() != Some(item.content_hash.as_str()) {
            return Ok(());
        }
        let tx = conn.unchecked_transaction()?;
        for ((chunk_id, _), vector) in item.chunks.iter().zip(vectors) {
            tx.execute(
                "INSERT OR REPLACE INTO chunk_vectors (chunk_id, document_id, dimensions, embedding_blob)
                 VALUES (?1, ?2, ?3, ?4)",
                params![chunk_id, item.doc_id, vector.len() as i64, encode_f32_blob(vector)],
            )?;
        }
        tx.execute(
            "UPDATE documents SET needs_embedding = 0 WHERE id = ?1",
            [item.doc_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}
