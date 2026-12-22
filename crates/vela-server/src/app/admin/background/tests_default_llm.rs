//! Background agents without an LLM chosen on the Admin web run on the server default LLM, and
//! follow it when it changes, without a restart.

use std::{path::PathBuf, sync::Arc};

use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};
use serde_json::{Value, json};

use crate::{
    app::{AppState, admin_web_token, router_with_state},
    config::AppConfig,
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
    services::task_flow::{
        LlmObservers, TaskMemoryAccess, init_from_app_config_with_catalog_and_observers,
        resolve_llm_provider_catalog,
    },
};

const CLAUDE: &str = "gateway:cc/claude-a";
const CODEX: &str = "gateway:cx/codex-b";

struct Fixture {
    base: String,
    token: String,
    orchestrator: Arc<orchestrator::Orchestrator>,
    server: tokio::task::JoinHandle<()>,
    temp: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
        let temp = std::env::temp_dir().join(format!("admin-default-llm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp).unwrap();
        let mut config: AppConfig = toml::from_str(&format!(
            "[server]\nbind='127.0.0.1:0'\npublic_ws_url='ws://127.0.0.1:0/voice/v1/'\n[database]\nurl='sqlite://{}?mode=rwc'\n[api]\nenabled=true\njwt_secret='default-llm-test-jwt-signing-secret-0123456789'\n",
            temp.join("server.db").display()
        ))
        .unwrap();
        config.orchestrator.enabled = true;
        config.orchestrator.store_dir = temp.join("store");
        config.orchestrator.reports_dir = temp.join("reports");
        config.orchestrator.work_dir = temp.join("work");
        config.orchestrator.prompts_dir = temp.join("prompts");
        config.orchestrator.skills_dir = Some(temp.join("skills"));
        config.wiki.vault_dir = temp.join("wiki");
        let database = Database::connect(&config.database).await.unwrap();
        let pool = database.pool().clone();
        let models = GatewayModels::new(Some(pool.clone()));
        for model in ["cc/claude-a", "cx/codex-b"] {
            models
                .create(GatewayModelSettings {
                    enabled: true,
                    tags: vec!["chat".to_owned()],
                    ..GatewayModelSettings::new(ModelRef::parse(model).unwrap(), model.to_owned())
                })
                .await
                .unwrap();
        }
        let resolver: Arc<dyn SecretResolver> =
            Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
        let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
            config.clone(),
            Arc::new(ProviderSet::unavailable()),
            Some(database),
            resolver,
            RuntimeLifecycle::from_config(&config),
        );
        let catalog = resolve_llm_provider_catalog(&state.task_flow()).await;
        let runtime = init_from_app_config_with_catalog_and_observers(
            &config,
            &catalog,
            TaskMemoryAccess {
                core: None,
                database: state.database.clone(),
            },
            LlmObservers::default(),
            state.get_or_init_wiki(),
        )
        .await
        .expect("the orchestrator starts without a default LLM");
        let orchestrator = runtime.orchestrator.clone().unwrap();
        state.background.orchestrator = runtime.orchestrator;
        state.background.model_gateway = runtime.model_gateway;
        admin_web_token::seed_default_admin_password(&pool).await;
        let router = router_with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let token = admin_web_token::admin_web_token(
            &reqwest::Client::new(),
            base.trim_end_matches("/api/admin"),
        )
        .await;
        Self {
            base,
            token,
            orchestrator,
            server,
            temp,
        }
    }

    fn agent_model(&self, id: &str) -> String {
        self.orchestrator
            .agents()
            .definitions()
            .into_iter()
            .find(|agent| agent.id == id)
            .unwrap()
            .provider_id
    }

    async fn settings(&self) -> Value {
        reqwest::Client::new()
            .get(format!("{}/background/settings", self.base))
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn choose_orchestrator_llm(&self, provider_ref: &str) {
        let revision = self.settings().await["revision"].as_i64().unwrap();
        let response = reqwest::Client::new()
            .put(format!("{}/background/settings", self.base))
            .bearer_auth(&self.token)
            .header("if-match", format!("\"{revision}\""))
            .json(&json!({ "orchestrator_llm_provider": provider_ref }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);
    }

    async fn set_default(&self, provider_ref: &str) {
        let response = reqwest::Client::new()
            .put(format!("{}/provider-defaults/llm", self.base))
            .bearer_auth(&self.token)
            .json(&json!({ "provider_key": provider_ref }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::NO_CONTENT);
    }

    async fn clear_default(&self) {
        let response = reqwest::Client::new()
            .delete(format!("{}/provider-defaults/llm", self.base))
            .bearer_auth(&self.token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::NO_CONTENT);
    }

    async fn stop(self) {
        self.server.abort();
        let _ = self.orchestrator.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.temp);
    }
}

#[tokio::test]
async fn running_agents_follow_the_server_default_llm() {
    let fx = Fixture::new().await;
    let settings = fx.settings().await;
    assert_eq!(settings["default_llm_provider"], Value::Null);
    assert_eq!(settings["orchestrator_llm_provider"], Value::Null);

    fx.set_default(CLAUDE).await;
    assert_eq!(fx.settings().await["default_llm_provider"], CLAUDE);
    assert_eq!(fx.agent_model("daily_root"), CLAUDE);
    assert_eq!(fx.agent_model("wiki_researcher"), CLAUDE);

    fx.set_default(CODEX).await;
    assert_eq!(fx.agent_model("daily_root"), CODEX);

    fx.clear_default().await;
    assert_eq!(fx.settings().await["default_llm_provider"], Value::Null);
    assert_ne!(fx.agent_model("daily_root"), CODEX);
    fx.stop().await;
}

#[tokio::test]
async fn a_web_choice_wins_until_it_is_cleared() {
    let fx = Fixture::new().await;
    fx.set_default(CLAUDE).await;

    fx.choose_orchestrator_llm(CODEX).await;
    assert_eq!(fx.agent_model("daily_root"), CODEX);
    assert_eq!(fx.agent_model("wiki_researcher"), CLAUDE);

    fx.choose_orchestrator_llm("").await;
    assert_eq!(fx.agent_model("daily_root"), CLAUDE);
    assert_eq!(
        fx.settings().await["orchestrator_llm_provider"],
        Value::Null
    );
    fx.stop().await;
}
