//! Call the host gateway with stream activity and bounded lifetime.
use super::watchdog::{Expiry, Watchdog};
use crate::{GatewayError, ModelGateway, ModelRequest, ModelResponse, StreamEvent, StreamSink};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

pub(crate) async fn complete(
    gateway: &dyn ModelGateway,
    request: &ModelRequest,
    cancel: &CancellationToken,
    sink: StreamSink<'_>,
) -> Result<ModelResponse, GatewayError> {
    let watchdog = Arc::new(Watchdog::new(request.limits.clone()));
    let activity = watchdog.clone();
    let forwarded = |event: StreamEvent| {
        activity.touch();
        sink(event);
    };
    tokio::select! {
        () = cancel.cancelled() => Err(GatewayError::Cancelled),
        expiry = watchdog.expired() => Err(match expiry {
            Expiry::Stalled => GatewayError::Stalled,
            Expiry::LimitExceeded => GatewayError::RequestLimitExceeded,
        }),
        response = gateway.complete(request, cancel, &forwarded) => response,
    }
}
