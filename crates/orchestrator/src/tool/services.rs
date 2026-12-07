use std::sync::Arc;

use crate::artifact::{ArtifactStore, ArtifactWriteScope};
use crate::store::SessionStore;
use crate::tool::{
    ArtifactReader, CancelSignal, OperationUpdate, ToolArtifacts, ToolCheckpoint, ToolContext,
    ToolError, ToolOperation, ToolOperationHandle, ToolScope,
};
use crate::{ArtifactInput, ArtifactRef};

#[derive(Clone)]
struct ScopedServices {
    store: SessionStore,
    artifacts: ArtifactStore,
    scope: ToolScope,
}

impl ToolContext {
    pub(crate) fn new(
        scope: ToolScope,
        cancel: CancelSignal,
        store: SessionStore,
        artifacts: ArtifactStore,
        progress: Option<super::ProgressFn>,
    ) -> Self {
        let services = Arc::new(ScopedServices {
            store,
            artifacts,
            scope: scope.clone(),
        });
        Self {
            scope,
            cancel,
            artifacts: services.clone(),
            checkpoint: services.clone(),
            operation: services,
            progress,
        }
    }
}

#[async_trait::async_trait]
impl ToolArtifacts for ScopedServices {
    async fn put(&self, input: ArtifactInput) -> Result<ArtifactRef, ToolError> {
        self.artifacts
            .put(&ArtifactWriteScope::from_tool_scope(&self.scope), input)
            .await
    }
    async fn open(&self, id: &str) -> Result<Box<dyn ArtifactReader>, ToolError> {
        Ok(Box::new(
            self.artifacts.open_for_tool(&self.scope, id).await?,
        ))
    }
}

#[async_trait::async_trait]
impl ArtifactReader for crate::artifact::ArtifactReader {
    fn metadata(&self) -> &ArtifactRef {
        self.metadata()
    }
    async fn read_chunk(&mut self, max_chunk: usize) -> Result<Option<Vec<u8>>, ToolError> {
        crate::artifact::ArtifactReader::read_chunk(self, max_chunk)
            .await
            .map_err(|e| ToolError {
                code: "ARTIFACT_INTEGRITY_ERROR".into(),
                message: e.message().to_owned(),
            })
    }
}

#[async_trait::async_trait]
impl ToolCheckpoint for ScopedServices {
    async fn current(&self) -> Result<Option<String>, ToolError> {
        self.store
            .current_checkpoint(&self.scope, &self.artifacts)
            .await
    }
    async fn commit(&self, id: &str, previous: Option<&str>) -> Result<(), ToolError> {
        self.store
            .commit_checkpoint(&self.scope, &self.artifacts, id, previous)
            .await
    }
}

#[async_trait::async_trait]
impl ToolOperationHandle for ScopedServices {
    fn is_available(&self) -> bool {
        true
    }
    fn now_secs(&self) -> i64 {
        self.store.now_secs()
    }
    async fn current(&self) -> Result<Option<ToolOperation>, ToolError> {
        self.store.current_operation(&self.scope).await
    }
    async fn begin(&self, deadline: i64, provider: &str) -> Result<ToolOperation, ToolError> {
        self.store
            .begin_operation(&self.scope, deadline, provider)
            .await
    }
    async fn advance(&self, update: OperationUpdate) -> Result<(), ToolError> {
        self.store.advance_operation(&self.scope, &update).await
    }
}
