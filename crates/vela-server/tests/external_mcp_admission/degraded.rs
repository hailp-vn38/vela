use super::harness::*;

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
    type Writer = LogCapture;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn capture_logs() -> (LogCapture, tracing::subscriber::DefaultGuard) {
    let capture = LogCapture::default();
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(capture.clone())
            .with_ansi(false)
            .finish(),
    );
    (capture, guard)
}

fn assert_degraded_reason(logs: &LogCapture, expected: &str, forbidden: &[&str]) {
    let captured = String::from_utf8_lossy(&logs.0.lock().unwrap()).into_owned();
    assert!(
        captured.contains("external_mcp_admission_degraded"),
        "expected the bounded degradation event, got: {captured}"
    );
    assert!(
        captured.contains(&format!("reason=\"{expected}\"")),
        "expected reason {expected}, got: {captured}"
    );
    for value in forbidden {
        assert!(!captured.contains(value), "log leaked {value}: {captured}");
    }
}

#[tokio::test(flavor = "current_thread")]
async fn binding_read_failure_is_logged_as_degraded_and_stays_fail_soft() {
    let voice = start(ConstantSecrets(None)).await;
    let database = Database::connect(&DatabaseConfig {
        url: "sqlite::memory:".into(),
        max_connections: 1,
        ..Default::default()
    })
    .await
    .unwrap();
    database.pool().close().await;
    let admission = vela_server::tools::external_mcp::ExternalMcpAdmission::new(
        database,
        Arc::clone(voice.state.external_mcp.as_ref().unwrap()),
        Arc::clone(&voice.state.secret_resolver),
    );

    let (logs, _guard) = capture_logs();
    assert!(admission.admit(1).await.is_empty());
    assert_degraded_reason(&logs, "bindings_unavailable", &["http://", "Bearer "]);
    voice.task.abort();
}

#[tokio::test(flavor = "current_thread")]
async fn observation_block_failure_is_logged_and_stays_fail_soft() {
    let server = start_mcp(McpBehaviour::with_tools(vec![recursive_tool()])).await;
    let voice = start(ConstantSecrets(None)).await;
    let pool = voice.database().await;
    seed(&pool).await;
    bind_server(&pool, "home", &server.url(), "{}", ("none", None, None)).await;
    sqlx::query("DROP TABLE external_tool_observations")
        .execute(&pool)
        .await
        .unwrap();
    let admission = voice.external_mcp_admission();

    let (logs, _guard) = capture_logs();
    assert!(admission.admit(1).await.is_empty());
    assert_degraded_reason(
        &logs,
        "observation_block_failed",
        &[&server.url(), "Bearer "],
    );
    voice.task.abort();
    server.task.abort();
}

#[tokio::test(flavor = "current_thread")]
async fn catalog_review_failure_is_logged_and_stays_fail_soft() {
    let server = start_mcp(McpBehaviour::with_tools(vec![tool("Light")])).await;
    let voice = start(ConstantSecrets(None)).await;
    let pool = voice.database().await;
    seed(&pool).await;
    bind_server(&pool, "home", &server.url(), "{}", ("none", None, None)).await;
    sqlx::query("DROP TABLE external_tool_observations")
        .execute(&pool)
        .await
        .unwrap();
    let admission = voice.external_mcp_admission();

    let (logs, _guard) = capture_logs();
    assert!(admission.admit(1).await.is_empty());
    assert_degraded_reason(&logs, "catalog_review_failed", &[&server.url(), "Bearer "]);
    voice.task.abort();
    server.task.abort();
}
