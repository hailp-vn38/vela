use super::voice_session::{OpenSession, VoiceSession};
use super::*;
use std::ops::ControlFlow;

/// The socket task of one admitted Voice connection: the ClientHello handshake, then reading
/// frames into the [`VoiceSession`] until something ends it. Building and tearing down the
/// session itself belongs to `VoiceSession`.
pub(super) async fn handle_socket(
    socket: WebSocket,
    config: Arc<AppConfig>,
    runtimes: SocketRuntimes,
    control: SessionControl,
) {
    let socket_started = Instant::now();
    let closes = session_closes(&control, &runtimes);
    // `control` itself is held to the end of this function: its registration is the connection's
    // place in the drain registry, and dropping it early would un-count a live session.
    let (mut sender, mut receiver) = socket.split();
    let write_timeout = Duration::from_millis(config.websocket.write_timeout_ms);
    let hello_wait_timer = runtimes
        .metrics
        .as_ref()
        .map(|metrics| metrics.timer(RuntimePhase::WsHelloWait));
    let first = tokio::select! {
        reason = closes.cancelled() => {
            // No Voice Session exists yet, so there is nothing to drain: close directly.
            match reason {
                CloseReason::Stopping => {}
                CloseReason::DrainDeadline => close_direct(&mut sender, write_timeout, 1001).await,
                CloseReason::Replaced | CloseReason::Revoked => {
                    close_direct(&mut sender, write_timeout, 1008).await;
                }
            }
            return;
        },
        first = timeout(Duration::from_millis(config.server.hello_timeout_ms), next_application_frame(&mut receiver)) => first,
    };
    drop(hello_wait_timer);
    let hello_init_timer = runtimes
        .metrics
        .as_ref()
        .map(|metrics| metrics.timer(RuntimePhase::WsHelloInit));
    let hello = match first {
        Ok(Some(Ok(message))) => message,
        _ => {
            close_direct(&mut sender, write_timeout, 1002).await;
            return;
        }
    };
    let text = match checked_text(hello, config.websocket.max_frame_bytes) {
        Ok(text) => text,
        Err(code) => {
            close_direct(&mut sender, write_timeout, code).await;
            return;
        }
    };
    let hello = match parse_client_message(&text) {
        Ok(ClientMessage::Hello(hello)) if hello.validate_v1().is_ok() => hello,
        _ => {
            close_direct(&mut sender, write_timeout, 1002).await;
            return;
        }
    };
    let features = crate::session::SessionFeatures::negotiate(
        if runtimes.assistant_connection.is_some() {
            crate::session::ConnectionKind::WebAssistant
        } else {
            crate::session::ConnectionKind::Device
        },
        &hello.features,
    );
    info!(
        event = "client_hello_accepted",
        transport = %hello.transport,
        "ClientHello accepted"
    );
    let Some(session) = VoiceSession::open(
        OpenSession {
            sender,
            config: &config,
            hello: &hello,
            features,
            closes: &closes,
            hello_init_timer,
            socket_started,
        },
        runtimes,
    )
    .await
    else {
        return;
    };

    let mut writer_stopped = session.writer_stopped();
    let idle_timeout = Duration::from_millis(config.websocket.idle_timeout_ms);
    loop {
        let idle_deadline = session.activity().last() + idle_timeout;
        tokio::select! {
            reason = closes.cancelled() => {
                session.end(reason).await;
                break;
            }
            // Transport idle (ADR 0020): no valid WebSocket frame in either direction for the
            // idle window. The writer may have sent while this branch slept, so the clock is read
            // again before closing.
            _ = tokio::time::sleep_until(idle_deadline), if !idle_timeout.is_zero() => {
                if session.activity().last() + idle_timeout > tokio::time::Instant::now() {
                    continue;
                }
                info!(event = "ws_idle_close", idle_timeout_ms = config.websocket.idle_timeout_ms, "closing a voice session with no transport activity");
                session.end_idle().await;
                break;
            }
            // The guard `wait_for` returns is not `Send`; drop it inside the branch future.
            _ = async { drop(writer_stopped.wait_for(|stopped| *stopped).await) } => {
                break;
            }
            next = receiver.next() => {
                session.activity().touch();
                let Some(next) = next else { break; };
                let step = match next {
                    Ok(Message::Text(text)) => session.on_text(&text).await,
                    Ok(Message::Binary(payload)) => session.on_binary(&payload).await,
                    Ok(Message::Close(frame)) => {
                        info!(
                            event = "ws_peer_closed",
                            ?frame,
                            "websocket peer closed connection"
                        );
                        ControlFlow::Break(())
                    }
                    Err(error) => {
                        warn!(
                            event = "ws_receive_failed",
                            outcome = "failure",
                            %error,
                            "websocket receive failed"
                        );
                        ControlFlow::Break(())
                    }
                    Ok(Message::Ping(_)) | Ok(Message::Pong(_)) => ControlFlow::Continue(()),
                };
                if step.is_break() {
                    break;
                }
            }
        }
    }
    session.close().await;
    // The session is finished: releasing its drain registration here is what lets a shutdown that
    // is waiting observe that this connection is gone.
    drop(control.registration);
    info!(
        event = "ws_session_disconnected",
        duration_ms = socket_started.elapsed().as_millis() as u64,
        "voice session disconnected"
    );
}

/// Every external signal that can end this connection, in the priority `SessionCloseSet` gives
/// them.
fn session_closes(control: &SessionControl, runtimes: &SocketRuntimes) -> SessionCloseSet {
    SessionCloseSet::new(
        control.stopping.clone(),
        control.drain_close.clone(),
        runtimes
            .assistant_connection
            .as_ref()
            .map(|c| (*c.close).clone()),
        [
            runtimes
                .system_mcp
                .as_ref()
                .and_then(crate::tools::host::HostRoute::revocation)
                .map(|token| (*token).clone()),
            runtimes
                .profile
                .external_mcp()
                .close_token()
                .map(|token| (*token).clone()),
            // The Speaker/grant/policy/template snapshot this session pinned. Cancelled by the
            // registry on any mutation that revokes it, exactly like the external tool guard.
            runtimes
                .speaker_observe
                .as_ref()
                .map(|observe| (*observe.security_token()).clone()),
        ],
    )
}
