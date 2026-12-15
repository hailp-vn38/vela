//! Model ref `<vendor>/<model>[@<account>]`: the one string that names a model served through
//! the gateway. Without `@account` the vendor's pool serves it; with it, that account does.

use std::fmt;

use thiserror::Error;

use crate::{GatewayBinding, GatewayVendor, valid_account_key};

const MAX_MODEL_CHARS: usize = 256;

/// A parsed model ref. Only `parse` builds one, so every value is well formed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelRef {
    vendor: GatewayVendor,
    model: String,
    account: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ModelRefError {
    #[error("model ref has no '/' between vendor and model")]
    MissingSeparator,
    #[error("unknown gateway vendor")]
    UnknownVendor,
    #[error("model name is empty")]
    MissingModel,
    #[error("model name has whitespace or is longer than 256 characters")]
    InvalidModel,
    #[error("account key after '@' is empty")]
    EmptyAccount,
    #[error("account key after '@' is not a valid account key")]
    InvalidAccount,
}

impl ModelRef {
    /// Splits at the first `/` and the first `@`. Vendor codes and names are case-insensitive;
    /// the model name keeps its case and may contain `/`.
    pub fn parse(raw: &str) -> Result<Self, ModelRefError> {
        let (vendor_raw, rest) = raw.split_once('/').ok_or(ModelRefError::MissingSeparator)?;
        let vendor = parse_vendor(vendor_raw).ok_or(ModelRefError::UnknownVendor)?;
        let (model_raw, account) = match rest.split_once('@') {
            Some((model, account)) => (model, Some(parse_account(account)?)),
            None => (rest, None),
        };
        Ok(Self {
            vendor,
            model: parse_model(model_raw)?,
            account,
        })
    }

    pub fn vendor(&self) -> GatewayVendor {
        self.vendor
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn account(&self) -> Option<&str> {
        self.account.as_deref()
    }

    /// The `llm_gateway_models` key: this ref without `@account`.
    pub(crate) fn model_key(&self) -> String {
        format!("{}/{}", short_code(self.vendor), self.model)
    }

    pub fn binding(&self) -> GatewayBinding {
        match &self.account {
            Some(account_key) => GatewayBinding::Account(account_key.clone()),
            None => GatewayBinding::Pool(self.vendor),
        }
    }
}

impl fmt::Display for ModelRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.model_key())?;
        if let Some(account) = &self.account {
            write!(f, "@{account}")?;
        }
        Ok(())
    }
}

/// The two-letter code that the canonical form uses for each vendor.
const fn short_code(vendor: GatewayVendor) -> &'static str {
    match vendor {
        GatewayVendor::Anthropic => "cc",
        GatewayVendor::OpenaiCodex => "cx",
        GatewayVendor::Gemini => "gm",
        GatewayVendor::GithubCopilot => "gh",
        GatewayVendor::Muse => "mu",
    }
}

fn parse_vendor(raw: &str) -> Option<GatewayVendor> {
    let lowered = raw.to_ascii_lowercase();
    GatewayVendor::ALL
        .into_iter()
        .find(|vendor| lowered == short_code(*vendor) || lowered == vendor.as_str())
}

fn parse_model(raw: &str) -> Result<String, ModelRefError> {
    if raw.is_empty() {
        return Err(ModelRefError::MissingModel);
    }
    if raw.chars().count() > MAX_MODEL_CHARS || raw.chars().any(char::is_whitespace) {
        return Err(ModelRefError::InvalidModel);
    }
    Ok(raw.to_owned())
}

fn parse_account(raw: &str) -> Result<String, ModelRefError> {
    if raw.is_empty() {
        return Err(ModelRefError::EmptyAccount);
    }
    if !valid_account_key(raw) {
        return Err(ModelRefError::InvalidAccount);
    }
    Ok(raw.to_owned())
}
