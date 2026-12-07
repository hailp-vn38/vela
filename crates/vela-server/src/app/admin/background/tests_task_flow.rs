//! The server on top of the `orchestrator` crate with a scripted model: an Admin creates a Task
//! over HTTP, the Task finishes and its detail and history are readable; a reminder created
//! through the Task tool suite lands in the schedule list.

use std::{sync::Arc, time::Duration};

use orchestrator::{
    AgentDefinition, AgentMode, Orchestrator, OrchestratorConfig, ScheduleFilter, ScopeFilter,
    TaskScope, TaskSource, test_support::ScriptedGateway,
};

use crate::{
    app::{AppState, admin_web_token, router_with_state},
    config::AppConfig,
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
};

struct Fixture {
    base: String,
    token: String,
    orchestrator: Arc<Orchestrator>,
    gateway: Arc<ScriptedGateway>,
    server: tokio::task::JoinHandle<()>,
    temp: std::path::PathBuf,
}

async fn fixture() -> Fixture {
    let temp = std::env::temp_dir().join(format!("admin-task-flow-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp).unwrap();
    let config: AppConfig = toml::from_str(&format!(
        "[server]\nbind='127.0.0.1:0'\npublic_ws_url='ws://127.0.0.1:0/voice/v1/'\n[database]\nurl='sqlite://{}?mode=rwc'\n[provider_defaults]\nvad='test'\nasr='test'\nllm='test'\ntts='test'\n[api]\nenabled=true\njwt_secret='task-flow-test-jwt-signing-secret-0123456789'\n",
        temp.join("server.db").display()
    ))
    .unwrap();
    let database = Database::connect(&config.database).await.unwrap();
    let resolver: Arc<dyn SecretResolver> = Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        resolver,
        RuntimeLifecycle::from_config(&config),
    );
    let gateway = ScriptedGateway::new();
    let mut orchestrator_config = OrchestratorConfig::new(temp.join("orch"));
    orchestrator_config.default_root_agent = Some("daily_root".to_owned());
    let orchestrator = Arc::new(
        Orchestrator::builder(orchestrator_config)
            .gateway(gateway.clone())
            .agents(vec![
                AgentDefinition::new("daily_root", "fake", "test-model")
                    .with_mode(AgentMode::Primary)
                    .with_instructions("test"),
            ])
            .build()
            .await
            .unwrap(),
    );
    state.orchestrator = Some(Arc::clone(&orchestrator));
    admin_web_token::seed_default_admin_password(state.database.as_ref().unwrap().pool()).await;
    let router = router_with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let token = admin_web_token::admin_web_token(
        &reqwest::Client::new(),
        base.trim_end_matches("/api/admin"),
    )
    .await;
    Fixture {
        base,
        token,
        orchestrator,
        gateway,
        server,
        temp,
    }
}

#[tokio::test]
async fn admin_created_task_finishes_and_its_detail_and_history_are_readable() {
    let fx = fixture().await;
    fx.gateway.push_text("All done.");
    let client = reqwest::Client::new();

    let created = client
        .post(format!("{}/jobs", fx.base))
        .bearer_auth(&fx.token)
        .json(&serde_json::json!({"goal": "Summarize the day"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), reqwest::StatusCode::CREATED);
    let created: serde_json::Value = created.json().await.unwrap();
    let id = created["id"].as_str().unwrap().to_owned();

    let mut detail = serde_json::Value::Null;
    for _ in 0..100 {
        detail = client
            .get(format!("{}/jobs/{id}", fx.base))
            .bearer_auth(&fx.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if detail["status"] == "succeeded" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(detail["status"], "succeeded", "{detail}");
    assert_eq!(detail["agent_runs"][0]["result"]["text"], "All done.");

    let history = client
        .get(format!("{}/jobs/{id}/events", fx.base))
        .bearer_auth(&fx.token)
        .send()
        .await
        .unwrap();
    assert_eq!(history.status(), reqwest::StatusCode::OK);
    let history: serde_json::Value = history.json().await.unwrap();
    assert!(
        history["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "{history}"
    );

    fx.server.abort();
    let _ = std::fs::remove_dir_all(&fx.temp);
}

#[tokio::test]
async fn reminder_created_through_the_task_tools_appears_in_the_schedule_list() {
    let fx = fixture().await;
    let scope = TaskScope::new("device:7", "agent:1");
    let created = fx
        .orchestrator
        .task_tools()
        .with_source(TaskSource::Voice)
        .call_raw(
            &scope,
            "reminder_create",
            serde_json::json!({"title": "Drink water", "delay_seconds": 3600}),
        )
        .await
        .unwrap();
    let schedule_id = created["schedule_id"].as_str().unwrap();

    let listed = fx
        .orchestrator
        .schedules()
        .list(&ScheduleFilter {
            scope: ScopeFilter::Of(scope),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(
        listed
            .iter()
            .any(|schedule| schedule.id == schedule_id && schedule.title == "Drink water"),
        "{listed:?}"
    );

    fx.server.abort();
    let _ = std::fs::remove_dir_all(&fx.temp);
}
