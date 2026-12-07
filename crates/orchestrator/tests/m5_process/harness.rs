//! M5 process harness: crash/lock thật bằng **process riêng** (SIGKILL), không chỉ object mock.
//!
//! Test binary tự re-exec chính nó ở vai "child" (`child_entry`, chỉ chạy khi có `M5_ROLE`):
//! child dựng Orchestrator thật trên store dùng chung, đưa run tới đúng cửa sổ crash rồi ngủ;
//! test cha chờ marker, `kill()` (SIGKILL — không có shutdown, không có Drop), rồi build lại
//! trên cùng store và kiểm tra recovery. OS advisory lock do kernel nhả khi process chết.
//!
//! Mode: fake gateway + SQLite/filesystem thật (không phải evidence provider live). Side effect
//! ở đây là file marker cục bộ: nó chứng minh engine không tự replay, không chứng minh
//! exactly-once ở hệ thống upstream.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AgentDefinition, AgentMode, AgentResult, CallerContext, HostTool, MessageRole, ModelResponse,
    OperatorContext, Orchestrator, OrchestratorConfig, PageRequest, RunStatus, ToolContext,
    ToolDescriptor, ToolEffect, ToolError, ToolOutcome,
};
use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

const CHILD_MAX_LIFETIME: Duration = Duration::from_secs(120);

/// Tool Mutating: ghi side effect (file marker) rồi chờ — process bị kill trước khi có result.
struct Charge {
    dir: PathBuf,
    runs: Arc<AtomicUsize>,
    /// `true` ở child (ghi marker rồi ngủ); `false` ở cha (chỉ đếm, không được chạy).
    crash_window: bool,
}

#[async_trait::async_trait]
impl HostTool for Charge {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "charge".into(),
            description: "charge a card".into(),
            input_schema: json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"],
                "additionalProperties": false
            }),
            effect: ToolEffect::Mutating,
        }
    }

    async fn execute(&self, ctx: ToolContext, _args: Value) -> Result<ToolOutcome, ToolError> {
        self.runs.fetch_add(1, Ordering::SeqCst);
        if self.crash_window {
            std::fs::write(self.dir.join("effect.marker"), "charged").unwrap();
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: "charged".into(),
            metadata: Value::Null,
        })
    }
}

pub fn agents(_dir: &Path) -> Vec<AgentDefinition> {
    vec![
        AgentDefinition::new("root", "fake", "model-x")
            .with_mode(AgentMode::Primary)
            .with_instructions("You are the root test agent.")
            .with_allowed_tools(["charge", "subagent"]),
        AgentDefinition::new("reviewer", "fake", "model-y")
            .with_mode(AgentMode::Subagent)
            .with_description("Reviews code and reports findings")
            .with_instructions("You are the reviewer test agent.")
            .with_allowed_tools(Vec::<String>::new()),
    ]
}

pub fn config(dir: &Path) -> OrchestratorConfig {
    let mut cfg = OrchestratorConfig::new(dir.join("store"));
    cfg.runtime.supervisor_sweep = Duration::from_millis(50);
    cfg.runtime.shutdown_grace = Duration::from_secs(5);
    cfg
}

pub fn prepare_dir(dir: &Path) {
    std::fs::write(dir.join("root.md"), "You are the root test agent.").unwrap();
    std::fs::write(dir.join("reviewer.md"), "You are the reviewer test agent.").unwrap();
}

pub fn alice() -> CallerContext {
    CallerContext::new("alice", "ws1")
}

pub fn operator() -> OperatorContext {
    OperatorContext::new("op-1", "alice", "ws1").with_resolve_capability()
}

pub async fn open(
    dir: &Path,
    gw: &Arc<ScriptedGateway>,
    runs: &Arc<AtomicUsize>,
    crash_window: bool,
) -> Result<Orchestrator, orchestrator::OrchestratorError> {
    Orchestrator::builder(config(dir))
        .gateway(gw.clone())
        .agents(agents(dir))
        .host_tools(vec![Arc::new(Charge {
            dir: dir.to_path_buf(),
            runs: runs.clone(),
            crash_window,
        })])
        .build()
        .await
}

// ─────────────────────────────── child role ───────────────────────────────

/// Không làm gì khi chạy như test thường; là thân của process con khi có `M5_ROLE`.
#[test]
fn child_entry() {
    let Ok(role) = std::env::var("M5_ROLE") else {
        return;
    };
    let dir = PathBuf::from(std::env::var("M5_DIR").expect("M5_DIR"));
    // Tự dọn nếu test cha chết trước khi kịp kill.
    std::thread::spawn(|| {
        std::thread::sleep(CHILD_MAX_LIFETIME);
        std::process::exit(3);
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    rt.block_on(async move {
        let gw = ScriptedGateway::new();
        let runs = Arc::new(AtomicUsize::new(0));
        match role.as_str() {
            "mutation" => {
                gw.push_tool_calls("", vec![("c1", "charge", json!({"text": "10 USD"}))]);
                gw.push_text("never");
            }
            "safe_point" => gw.hold(),
            "child" => {
                gw.push_tool_calls(
                    "",
                    vec![(
                        "c1",
                        "subagent",
                        json!({"agent": "reviewer", "description": "d", "prompt": "review"}),
                    )],
                );
                gw.push_delayed(
                    Duration::from_secs(600),
                    ModelResponse {
                        text: "never".into(),
                        finish_reason: "end_turn".into(),
                        tool_calls: Vec::new(),
                        usage: None,
                    },
                );
            }
            other => panic!("unknown role {other}"),
        }
        let o = open(&dir, &gw, &runs, true).await.expect("child build");
        let sid = o.sessions().create(&alice(), "root").await.unwrap();
        let t = o
            .sessions()
            .submit(&alice(), &sid, "do the task")
            .await
            .unwrap();
        wait(|| match role.as_str() {
            "mutation" => dir.join("effect.marker").exists(),
            "safe_point" => gw.call_count() >= 1,
            _ => gw.call_count() >= 2,
        })
        .await;
        std::fs::write(
            dir.join("ids.json"),
            json!({ "session": sid, "turn": t.turn_id }).to_string(),
        )
        .unwrap();
        // Báo sẵn sàng sau cùng; cha kill ngay khi thấy file này.
        std::fs::write(dir.join("ready"), "1").unwrap();
        std::future::pending::<()>().await;
    });
}

pub async fn wait(mut cond: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !cond() {
        assert!(tokio::time::Instant::now() < deadline, "condition not met");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// ─────────────────────────────── parent helpers ───────────────────────────────

pub struct Spawned {
    child: Child,
    pub session: String,
    pub turn: String,
}

pub async fn spawn_child(dir: &Path, role: &str) -> Spawned {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "harness::child_entry",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("M5_ROLE", role)
        .env("M5_DIR", dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn child process");
    let ready = dir.join("ready");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    while !ready.exists() {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("child exited early: {status}");
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "child never became ready"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ids: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("ids.json")).unwrap()).unwrap();
    Spawned {
        child,
        session: ids["session"].as_str().unwrap().to_owned(),
        turn: ids["turn"].as_str().unwrap().to_owned(),
    }
}

impl Spawned {
    /// SIGKILL: không shutdown, không Drop, không flush.
    pub fn crash(&mut self) {
        self.child.kill().unwrap();
        let status = self.child.wait().unwrap();
        assert!(!status.success(), "child must have been killed: {status}");
    }
}

pub async fn sql(dir: &Path) -> SqliteConnection {
    let opts = SqliteConnectOptions::new()
        .filename(dir.join("store").join("orchestrator.db"))
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    SqliteConnection::connect_with(&opts).await.unwrap()
}

pub async fn wait_terminal(o: &Orchestrator, s: &str, t: &str) -> AgentResult {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let r = o.sessions().result(&alice(), s, t).await.unwrap();
        if r.status != RunStatus::Running {
            return r;
        }
        assert!(tokio::time::Instant::now() < deadline, "run stuck: {r:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

pub async fn tool_texts(o: &Orchestrator, s: &str) -> Vec<String> {
    o.sessions()
        .history(&alice(), s, PageRequest::first(100))
        .await
        .unwrap()
        .items
        .into_iter()
        .filter(|m| m.role == MessageRole::Tool)
        .map(|m| m.text)
        .collect()
}
