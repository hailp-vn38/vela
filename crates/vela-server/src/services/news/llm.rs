use std::sync::Arc;

use news::{Llm, LlmError};
use orchestrator::{ModelGateway, ModelMessage, ModelRequest, ModelRole, RequestLimits};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::services::task_flow::model_gateway::{ChatModel, ServerModelGateway};

/// One chat LLM News may translate with; `key` is the provider ref that
/// `NewsSettings::llm_provider` stores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct NewsLlmChoice {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) model: String,
    pub(crate) is_default: bool,
}

/// Provider ref of the server's default LLM, as stored on the Admin web (ADR 0171); empty when
/// none is stored.
pub(crate) async fn default_provider_ref(database: Option<&crate::database::Database>) -> String {
    let Some(database) = database else {
        return String::new();
    };
    database
        .server_provider_defaults()
        .await
        .unwrap_or_default()
        .into_iter()
        .find_map(|(kind, reference)| (kind == "llm").then_some(reference))
        .unwrap_or_default()
}

/// Chat LLMs from the database and the LLM Gateway, as last loaded into the gateway.
pub(crate) fn news_llm_choices(
    gateway: &ServerModelGateway,
    default_ref: &str,
) -> Vec<NewsLlmChoice> {
    choices_from(gateway.chat_models(), default_ref)
}

fn choices_from(models: Vec<ChatModel>, default_ref: &str) -> Vec<NewsLlmChoice> {
    models
        .into_iter()
        .map(|model| NewsLlmChoice {
            is_default: model.provider_ref == default_ref,
            key: model.provider_ref,
            name: model.name,
            model: model.model,
        })
        .collect()
}

type ChatModels = Arc<dyn Fn() -> Vec<ChatModel> + Send + Sync>;

/// Where the LLM used when no provider is named comes from.
enum DefaultLlm {
    /// The server default stored in the database, read on every call so a change applies at once.
    Stored(Option<crate::database::Database>),
    #[cfg(test)]
    Fixed(String),
}

impl DefaultLlm {
    async fn provider_ref(&self) -> String {
        match self {
            Self::Stored(database) => default_provider_ref(database.as_ref()).await,
            #[cfg(test)]
            Self::Fixed(reference) => reference.clone(),
        }
    }
}

pub(crate) struct NewsLlm {
    gateway: Arc<dyn ModelGateway>,
    chat_models: ChatModels,
    default_llm: DefaultLlm,
}

impl NewsLlm {
    pub(crate) fn new(
        gateway: Arc<ServerModelGateway>,
        database: Option<crate::database::Database>,
    ) -> Self {
        let models = Arc::clone(&gateway);
        Self {
            gateway,
            chat_models: Arc::new(move || models.chat_models()),
            default_llm: DefaultLlm::Stored(database),
        }
    }

    #[cfg(test)]
    fn with_models(
        gateway: Arc<dyn ModelGateway>,
        chat_models: ChatModels,
        default_ref: String,
    ) -> Self {
        Self {
            gateway,
            chat_models,
            default_llm: DefaultLlm::Fixed(default_ref),
        }
    }
}

#[async_trait::async_trait]
impl Llm for NewsLlm {
    async fn complete(&self, provider: &str, system: &str, user: &str) -> Result<String, LlmError> {
        let default_ref = self.default_llm.provider_ref().await;
        let wanted = if provider.is_empty() {
            default_ref.as_str()
        } else {
            provider
        };
        let choice = choices_from((self.chat_models)(), &default_ref)
            .into_iter()
            .find(|choice| choice.key == wanted)
            .ok_or_else(|| LlmError(format!("news LLM provider `{wanted}` is not available")))?;
        let request = ModelRequest {
            provider_id: choice.key,
            model_id: choice.model,
            system: system.to_owned(),
            messages: vec![ModelMessage::text(ModelRole::User, user)],
            tools: Vec::new(),
            params: Default::default(),
            limits: RequestLimits::default(),
        };
        let response = self
            .gateway
            .complete(&request, &CancellationToken::new(), &|_| {})
            .await
            .map_err(|error| LlmError(error.message().to_owned()))?;
        Ok(response.text)
    }
}

#[cfg(test)]
#[path = "llm_tests.rs"]
mod tests;
