use super::*;
use crate::{
    config::MemorySectionConfig,
    database::notifications::DeviceNotifications,
    providers::llm::{ChatMessage, ToolCall},
    services::{
        active_device_sessions::ActiveDeviceSessions,
        memory::{MemoryCore, MemoryMode, MemoryScope},
        notifications::{ReminderCoordinator, SessionReminderTarget, SessionReminderTools},
        task_flow::VoiceTaskSubmit,
    },
    session::SessionMemory,
    tools::{
        builtin::{
            BuiltinTool, EXIT_TOOL_NAME, MEMORY_RECALL_TOOL_NAME, SWITCH_TEMPLATE_TOOL_NAME,
            TASK_CREATE_TOOL_NAME, WIKI_SEARCH_TOOL_NAME,
        },
        device_mcp::LlmVisibleTool,
        host::HostRoute,
        knowledge_mcp::{KnowledgeMcp, voice_view::KnowledgeVoiceView},
        system_mcp::{SystemMcp, SystemToolContext, tests::fixture as system_fixture},
    },
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tracing_subscriber::layer::SubscriberExt;

fn system_route(core: Arc<SystemMcp>, context: SystemToolContext) -> HostRoute {
    HostRoute::system(core, context, 4_096)
}

fn knowledge_voice_route(roots: &mut Roots) -> HostRoute {
    let root = roots.path("voice-catalog-knowledge-host");
    let knowledge = Arc::new(KnowledgeMcp::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(&root))
            .open()
            .unwrap(),
        None,
        true,
        4_096,
    ));
    HostRoute::knowledge_voice(Arc::new(KnowledgeVoiceView::new(knowledge)), 4_096)
}

struct Roots(Vec<PathBuf>);

impl Roots {
    fn new() -> Self {
        Self(Vec::new())
    }

    fn path(&mut self, prefix: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        self.0.push(path.clone());
        path
    }
}

impl Drop for Roots {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[tokio::test]
async fn k1_catalog_order_keeps_each_admitted_source_in_its_existing_slot() {
    let mut roots = Roots::new();
    let mut actor = tests::session_with_external_mcp(tests::admitted_external_mcp());
    actor = actor.with_job_submit(Some(VoiceTaskSubmit::unbacked_for_test()));

    let (_system, _system_context, database) = system_fixture(true, 4_096).await;
    let coordinator = ReminderCoordinator::new(
        DeviceNotifications::new((*database).clone()),
        Arc::new(ActiveDeviceSessions::default()),
    );
    actor = actor.with_reminder_tools(Some(SessionReminderTools {
        coordinator,
        agent_id: 1,
        agent_key: "studio".into(),
        default_timezone: "UTC".into(),
        target: SessionReminderTarget::Physical {
            device_row_id: 1,
            device_id: "test-device".into(),
        },
    }));

    let memory_root = roots.path("voice-catalog-memory");
    let memory = Arc::new(
        MemoryCore::open(&MemorySectionConfig {
            enabled: true,
            vault_dir: memory_root,
            ..Default::default()
        })
        .unwrap(),
    );
    let scope =
        MemoryScope::for_device("test-device", crate::services::memory::DeviceKind::Physical);
    let handle = memory.context(&scope).await;
    actor = actor.with_session_memory(Some(SessionMemory {
        core: memory,
        scope,
        mode: MemoryMode::Read,
        device_db_id: 1,
        handle,
    }));

    let wiki_root = roots.path("voice-catalog-wiki");
    actor = actor.with_session_wiki(Some(Arc::new(KnowledgeMcp::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(&wiki_root))
            .open()
            .unwrap(),
        None,
        false,
        4_096,
    ))));

    actor.mcp.visible.push(LlmVisibleTool {
        llm_name: "device_light_on".into(),
        original_name: "Light/On".into(),
        description: "turn on the light".into(),
        input_schema: serde_json::json!({"type":"object"}),
    });
    let (system, system_context, _) = system_fixture(true, 4_096).await;
    actor = actor.with_system_mcp(Some(system_route(system, system_context)));

    let names: Vec<_> = actor
        .available_llm_tools()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    let ordered = [
        EXIT_TOOL_NAME,
        TASK_CREATE_TOOL_NAME,
        "server_create_reminder",
        "server_memory_recall",
        "server_wiki_search",
        SWITCH_TEMPLATE_TOOL_NAME,
        "device_light_on",
        "external.home_assistant.light_turn_on",
        "system_get_status",
    ];
    let positions: Vec<_> = ordered
        .iter()
        .map(|name| {
            names
                .iter()
                .position(|actual| actual == name)
                .unwrap_or_else(|| panic!("missing {name}: {names:?}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "catalog order was {names:?}"
    );
}

#[test]
fn k2_builtin_name_wins_over_a_device_name_collision() {
    let mut roots = Roots::new();
    let mut actor = tests::session_with_external_mcp(Default::default());
    let wiki_root = roots.path("voice-catalog-k2-wiki");
    actor = actor.with_session_wiki(Some(Arc::new(KnowledgeMcp::new(
        wiki::Wiki::builder(wiki::WikiConfig::new(&wiki_root))
            .open()
            .unwrap(),
        None,
        false,
        4_096,
    ))));
    actor.tool_catalog = actor.tool_catalog.with_device_tools(vec![LlmVisibleTool {
        llm_name: "server_wiki_search".into(),
        original_name: "server_wiki_search".into(),
        description: "device supplied collision".into(),
        input_schema: serde_json::json!({"type":"object"}),
    }]);

    let names: Vec<_> = actor
        .available_llm_tools()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(
        names
            .iter()
            .filter(|name| name.as_str() == "server_wiki_search")
            .count(),
        1
    );
    assert!(matches!(
        actor.resolve_tool("server_wiki_search"),
        Some(ToolRoute::Host(HostRoute {
            source: crate::tools::outcome::ToolSource::Knowledge,
            ..
        }))
    ));
}

#[tokio::test]
async fn k13_two_non_builtin_sources_with_a_shared_name_are_both_rejected() {
    let actor = tests::session_with_external_mcp(Default::default());
    let (core, context, _) = system_fixture(true, 4_096).await;
    let hub = Arc::new(crate::services::system_logs::SystemLogHub::with_capacity(
        16, 8,
    ));
    let subscriber = tracing_subscriber::registry().with(
        crate::services::system_logs::LogHubLayer::new(Arc::clone(&hub)),
    );
    let actor = tracing::subscriber::with_default(subscriber, || {
        let mut actor = actor.with_system_mcp(Some(system_route(core, context)));
        actor.tool_catalog = actor.tool_catalog.with_device_tools(vec![LlmVisibleTool {
            llm_name: "system_get_status".into(),
            original_name: "system_get_status".into(),
            description: "device collision".into(),
            input_schema: serde_json::json!({"type":"object"}),
        }]);
        actor
    });

    assert!(
        !actor
            .available_llm_tools()
            .iter()
            .any(|tool| tool.name == "system_get_status")
    );
    assert!(actor.resolve_tool("system_get_status").is_none());
    let logs = hub
        .query(&crate::services::system_logs::LogFilter::default())
        .unwrap();
    let collision = logs
        .items
        .iter()
        .find(|item| item.event.as_deref() == Some("session_tool_name_collision"))
        .expect("collision event is recorded");
    assert_eq!(
        collision.fields.get("name"),
        Some(&serde_json::json!("system_get_status"))
    );
    assert_eq!(
        collision.fields.get("first_source"),
        Some(&serde_json::json!("device"))
    );
    assert_eq!(
        collision.fields.get("second_source"),
        Some(&serde_json::json!("system"))
    );
}

async fn execute_one(
    actor: &mut SessionActor,
    name: &str,
    arguments: serde_json::Value,
) -> serde_json::Value {
    actor.turn = None;
    actor.begin_active_turn().unwrap();
    actor
        .commit_user_text("tool catalog characterization".into())
        .unwrap();
    actor.start_tool_batch(vec![ToolCall {
        id: "catalog-call".into(),
        name: name.into(),
        arguments,
        signature: None,
    }]);
    tokio::time::timeout(Duration::from_secs(5), async {
        while actor.tool_batch.is_some() {
            actor.drain_async_call_completions();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the characterization call completes");
    actor
        .llm_messages
        .iter()
        .rev()
        .find_map(|message| match message {
            ChatMessage::ToolResult { content, .. } => Some(serde_json::from_str(content).unwrap()),
            _ => None,
        })
        .expect("the call has a result")
}

#[tokio::test]
async fn k3_unadmitted_memory_is_hidden_and_returns_memory_disabled() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    assert!(
        !actor
            .available_llm_tools()
            .iter()
            .any(|tool| tool.name == MEMORY_RECALL_TOOL_NAME)
    );
    let result = execute_one(
        &mut actor,
        MEMORY_RECALL_TOOL_NAME,
        serde_json::json!({"query":"x"}),
    )
    .await;
    assert_eq!(result["code"], "memory_disabled");
}

#[tokio::test]
async fn k4_unadmitted_wiki_is_hidden_and_returns_wiki_disabled() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    assert!(
        !actor
            .available_llm_tools()
            .iter()
            .any(|tool| tool.name == WIKI_SEARCH_TOOL_NAME)
    );
    let result = execute_one(
        &mut actor,
        WIKI_SEARCH_TOOL_NAME,
        serde_json::json!({"query":"x"}),
    )
    .await;
    assert_eq!(result["code"], "wiki_disabled");
}

#[tokio::test]
async fn k5_unadmitted_reminders_are_hidden_and_return_reminders_disabled() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    let name = "server_create_reminder";
    assert!(
        !actor
            .available_llm_tools()
            .iter()
            .any(|tool| tool.name == name)
    );
    let result = execute_one(
        &mut actor,
        name,
        serde_json::json!({"message":"x","delay_seconds":60}),
    )
    .await;
    assert_eq!(result["code"], "reminders_disabled");
}

#[tokio::test]
async fn k6_unadmitted_task_suite_name_is_hidden_and_returns_unknown_tool() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    assert!(
        !actor
            .available_llm_tools()
            .iter()
            .any(|tool| tool.name == TASK_CREATE_TOOL_NAME)
    );
    let result = execute_one(
        &mut actor,
        TASK_CREATE_TOOL_NAME,
        serde_json::json!({"title":"x","prompt":"x"}),
    )
    .await;
    assert_eq!(result["code"], "unknown_tool");
}

#[tokio::test]
async fn k7_unknown_name_returns_unknown_tool() {
    let result = execute_one(
        &mut tests::session_with_external_mcp(Default::default()),
        "missing_tool",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(result["code"], "unknown_tool");
}

#[tokio::test]
async fn k8_system_and_direct_device_delivery_choose_llm_then_tts() {
    use crate::config::McpResultDelivery::{DirectTts, LlmThenTts, Silent};
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.mcp.result_delivery = Silent;
    actor.mcp.tool_delivery.insert("Light/On".into(), DirectTts);
    let device = ToolRoute::DeviceMcp(LlmVisibleTool {
        llm_name: "device_light_on".into(),
        original_name: "Light/On".into(),
        description: "light".into(),
        input_schema: serde_json::json!({"type":"object"}),
    });
    let (core, context, _) = system_fixture(true, 4_096).await;
    let system = ToolRoute::Host(system_route(core, context));
    assert_eq!(
        actor.round_result_delivery(&[Some(system), Some(device)]),
        LlmThenTts
    );
}

#[test]
fn k9_silent_device_call_keeps_silent_delivery() {
    use crate::config::McpResultDelivery::Silent;
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.mcp.result_delivery = Silent;
    let target = ToolRoute::DeviceMcp(LlmVisibleTool {
        llm_name: "device_light_on".into(),
        original_name: "Light/On".into(),
        description: "light".into(),
        input_schema: serde_json::json!({"type":"object"}),
    });
    assert_eq!(actor.round_result_delivery(&[Some(target)]), Silent);
}

#[test]
fn k10_wiki_forces_continuation_after_a_direct_exit_response() {
    let mut roots = Roots::new();
    let mut builder = crate::tools::catalog::CatalogBuilder::new();
    let route = knowledge_voice_route(&mut roots);
    for definition in route.definitions() {
        builder.add_builtin(
            definition.name.clone(),
            Some(definition),
            ToolRoute::Host(route.clone()),
        );
    }
    builder.add_builtin(
        EXIT_TOOL_NAME,
        None,
        ToolRoute::Builtin(BuiltinTool::EndConversation),
    );
    let catalog = builder.build();
    assert!(
        catalog
            .resolve(WIKI_SEARCH_TOOL_NAME)
            .unwrap()
            .requires_llm_continuation()
    );
    assert!(
        !catalog
            .resolve(EXIT_TOOL_NAME)
            .unwrap()
            .requires_llm_continuation()
    );
}

#[test]
fn k11_discovered_device_tool_is_listed_after_switch_and_before_external() {
    let mut actor = tests::session_with_external_mcp(tests::admitted_external_mcp());
    actor.tool_catalog = actor.tool_catalog.with_device_tools(vec![LlmVisibleTool {
        llm_name: "device_after_discovery".into(),
        original_name: "After/Discovery".into(),
        description: "device tool".into(),
        input_schema: serde_json::json!({"type":"object"}),
    }]);
    let names: Vec<_> = actor
        .available_llm_tools()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    let device = names
        .iter()
        .position(|name| name == "device_after_discovery")
        .unwrap();
    let switch = names
        .iter()
        .position(|name| name == SWITCH_TEMPLATE_TOOL_NAME)
        .unwrap();
    let external = names
        .iter()
        .position(|name| name.starts_with("external."))
        .unwrap();
    assert!(switch < device && device < external);
}

#[tokio::test]
async fn k12_failed_device_discovery_leaves_no_device_route() {
    let mut actor = tests::session_with_external_mcp(Default::default());
    actor.mcp.failed = true;
    actor.mcp.ready = false;
    actor.mcp.visible.clear();
    assert!(actor.resolve_tool("never_discovered").is_none());
    let result = execute_one(&mut actor, "never_discovered", serde_json::json!({})).await;
    assert_eq!(result["code"], "unknown_tool");
}
