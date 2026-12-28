use anyhow::Context;
use std::sync::Arc;
use vela_server::{
    app::Startup, config::AppConfig, lifecycle::CONTROLLED_CLOSE_SETTLE,
    startup_handshake::StartupHandshake,
};

fn main() -> anyhow::Result<()> {
    // Read before serving: an upgrade may replace the file while this process runs.
    let executable = std::env::current_exe();
    if run()? {
        // The runtime is gone by now, and with it every socket and child process it owned.
        return run_again(&executable.context("find the server executable")?);
    }
    Ok(())
}

/// Replaces this process with a fresh one, same arguments and environment. The process id stays,
/// so Docker or a supervisor sees no exit.
#[cfg(unix)]
fn run_again(executable: &std::path::Path) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new(executable)
        .args(std::env::args_os().skip(1))
        .exec();
    Err(error).context("restart the server")
}

#[cfg(not(unix))]
fn run_again(executable: &std::path::Path) -> anyhow::Result<()> {
    std::process::Command::new(executable)
        .args(std::env::args_os().skip(1))
        .spawn()
        .context("restart the server")?;
    Ok(())
}

/// Serves until told to stop; `true` when an Admin asked for a restart.
#[tokio::main]
async fn run() -> anyhow::Result<bool> {
    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("install Rustls ring CryptoProvider"))?;
    vela_server::services::system_logs::init_tracing_subscriber(
        vela_server::services::system_logs::SystemLogHub::global(),
    );
    let path = vela_server::config::env_var("VELA_CONFIG").unwrap_or_else(|| "config.toml".into());
    // Password recovery needs only the database section, so it skips provider validation: an
    // operator whose provider config is broken can still reset the Admin Password.
    if std::env::args().nth(1).as_deref() == Some("reset-admin-password") {
        let config = AppConfig::parse_and_resolve(&path).with_context(|| format!("load {path}"))?;
        vela_server::app::reset_admin_password(&config.database)
            .await
            .context("reset Admin Password")?;
        println!(
            "Admin Password reset to the default (admin). Password Login is on and the password must be changed at the next sign-in. A running server must be restarted before it uses the reset."
        );
        return Ok(false);
    }
    if std::env::args().nth(1).as_deref() == Some("restore-database") {
        let source = std::env::args_os()
            .nth(2)
            .context("usage: vela-server restore-database <backup directory or database file>")?;
        let config = AppConfig::parse_and_resolve(&path).with_context(|| format!("load {path}"))?;
        let restored = vela_server::services::backup::restore(&config, source.as_ref())
            .await
            .context("restore database")?;
        for file in restored.files {
            println!("Restored {}", file.display());
        }
        for name in restored.missing {
            println!("Not in this backup, left unchanged: {name}");
        }
        println!(
            "The replaced files are kept beside them as *.before-restore-*. Start the server."
        );
        return Ok(false);
    }
    let config = AppConfig::load(&path).with_context(|| format!("load {path}"))?;
    // Fixed before startup loads any provider: ONNX Runtime builds its environment only once.
    vela_server::providers::vad::silero::configure_onnx_threading(
        config.runtime.onnx.shared_pool_threads,
    )
    .map_err(|error| anyhow::anyhow!("configure ONNX Runtime threading: {error}"))?;
    // Built before startup so the listener, every admitted Voice Session and the shutdown sequence
    // all hold the same admission gate and drain registry. Building it afterwards would leave the
    // process briefly running with two lifecycles and no shared decision between them.
    let lifecycle = vela_server::lifecycle::RuntimeLifecycle::from_config(&config);
    let mut startup = Startup::new(config.clone()).with_lifecycle(lifecycle.clone());
    if let Some(path) = &config.deployment.credential_keys_file {
        let cipher = vela_server::database::credentials::CredentialCipher::from_file(path)
            .map_err(|_| {
                anyhow::anyhow!("load credential encryption keys from {}", path.display())
            })?;
        startup = startup.with_secret_resolver(Arc::new(cipher));
    }
    let app = startup
        .run()
        .await
        .context("initialize database and local providers")?;
    let handshake = StartupHandshake::from_env()?;
    let bind_address = handshake
        .as_ref()
        .map_or(config.server.bind, StartupHandshake::bind_address);
    let listener = tokio::net::TcpListener::bind(bind_address).await?;
    let address = listener.local_addr()?;
    if let Some(handshake) = &handshake
        && let Err(error) = handshake.publish(address)
    {
        drop(listener);
        return Err(error);
    }
    tracing::info!(
        subsystem = "system",
        event = "server_listening",
        address = %address,
        "voice protocol server listening"
    );
    let listening = lifecycle.listening().clone();
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(listening.cancelled_owned())
            .await
    });
    let restart = tokio::select! {
        () = shutdown_signal() => false,
        () = lifecycle.restart().cancelled() => true,
    };
    // The ordered shutdown: close the admission gate so nothing new starts, drain the sessions this
    // process already admitted, controlled-close whatever is still open at the deadline, and flush
    // the archival writer inside that same deadline.
    let report = lifecycle.shutdown().await;
    tracing::info!(
        subsystem = "system",
        event = "voice_session_drain_completed",
        outcome = ?report.outcome,
        controlled_closes = report.controlled_closes,
        history_flushed = report.history_flushed,
        provider_resources_drained = ?report.provider_resources_drained,
        "Voice Sessions drained"
    );
    // Every session has been asked to close, so this only waits for the closes to land. It is
    // bounded rather than open-ended, and it is the last thing that may end a process abruptly:
    // a session that has already stopped answering its controlled close is not something a longer
    // wait fixes.
    match tokio::time::timeout(CONTROLLED_CLOSE_SETTLE, &mut server).await {
        Ok(result) => result.context("join server shutdown")??,
        Err(_) => {
            tracing::warn!(
                subsystem = "system",
                event = "voice_session_close_timeout",
                ?CONTROLLED_CLOSE_SETTLE,
                "Voice Sessions did not finish their controlled close in time; abandoning them"
            );
            server.abort();
            let _ = server.await;
        }
    }
    Ok(restart)
}

#[cfg(unix)]
async fn shutdown_signal() {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    tracing::info!(
        subsystem = "system",
        event = "shutdown_signal_received",
        "shutdown signal received"
    );
}

#[cfg(not(unix))]
async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!(
        subsystem = "system",
        event = "shutdown_signal_received",
        "shutdown signal received"
    );
}
