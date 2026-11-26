use std::{str::FromStr, time::Duration};

use cron::Schedule;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;
use web_crawl::{AuthCheck, CrawlSpec, RenderPolicy, Scope, ScopeRoot, UrlPattern};

const DEFAULT_MIN_TEXT_CHARS: usize = 200;
const DEFAULT_EXCLUDES: [&str; 5] = [
    "*/logout*",
    "*/signout*",
    "*/delete*",
    "*/settings*",
    "*/account*",
];
const BUILTIN_FLOW_DOCUMENTS: [&str; 1] = [include_str!(
    "../../../builtin-crawl-flows/rust-lang-home.toml"
)];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrawlFlow {
    pub id: String,
    pub title: String,
    pub allowed_hosts: Vec<String>,
    #[serde(default)]
    pub schedule: Option<String>,
    #[serde(default = "default_timezone")]
    pub timezone: String,
    #[serde(default)]
    pub auth: AuthSpec,
    pub crawl: CrawlDefinition,
}

fn default_timezone() -> String {
    "Asia/Ho_Chi_Minh".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthSpec {
    None {
        #[serde(default)]
        verify: Option<VerifySpec>,
    },
    Header {
        header: String,
        #[serde(default)]
        scheme: Option<String>,
        #[serde(default)]
        verify: Option<VerifySpec>,
    },
    CapturedCookies {
        #[serde(default)]
        login_url: Option<Url>,
        #[serde(default)]
        verify: Option<VerifySpec>,
    },
    Form {
        #[serde(default)]
        login_url: Option<Url>,
        username_selector: String,
        password_selector: String,
        submit_selector: String,
        #[serde(default)]
        verify: Option<VerifySpec>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifySpec {
    pub url: Url,
    #[serde(default)]
    pub logged_in_selector: Option<String>,
    #[serde(default)]
    pub not_redirect_to: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrawlDefinition {
    pub seeds: Vec<Url>,
    pub scope: CrawlScope,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default = "default_max_pages")]
    pub max_pages: usize,
    #[serde(default = "default_max_depth")]
    pub max_depth: u32,
    #[serde(default = "default_host_delay_ms")]
    pub min_host_delay_ms: u64,
    #[serde(default)]
    pub render: RenderMode,
    #[serde(default)]
    pub min_text_chars: Option<usize>,
    #[serde(default)]
    pub content_selector: Option<String>,
    #[serde(default = "default_true")]
    pub obey_robots: bool,
}

fn default_max_pages() -> usize {
    200
}

fn default_max_depth() -> u32 {
    3
}

fn default_host_delay_ms() -> u64 {
    2_000
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderMode {
    #[default]
    Never,
    Always,
    WhenEmpty,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrawlScope {
    #[serde(default)]
    pub same_host: Option<bool>,
    #[serde(default)]
    pub url_prefix: Option<Url>,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
#[error("invalid {field}: {reason}")]
pub struct FlowValidationError {
    pub field: &'static str,
    pub reason: &'static str,
}

impl FlowValidationError {
    fn new(field: &'static str, reason: &'static str) -> Self {
        Self { field, reason }
    }
}

impl Default for AuthSpec {
    fn default() -> Self {
        Self::None { verify: None }
    }
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum CrawlFlowError {
    #[error("crawl flow document is invalid")]
    InvalidDocument,
    #[error(transparent)]
    Validation(#[from] FlowValidationError),
}

#[derive(Clone, Debug)]
pub struct BuiltinCrawlFlow {
    pub flow: CrawlFlow,
    pub enabled: bool,
}

pub fn builtin_flows() -> Result<Vec<BuiltinCrawlFlow>, CrawlFlowError> {
    BUILTIN_FLOW_DOCUMENTS
        .into_iter()
        .map(parse_builtin_flow)
        .collect()
}

pub fn validate_builtin_flows() -> Result<(), CrawlFlowError> {
    builtin_flows().map(|_| ())
}

fn parse_builtin_flow(document: &str) -> Result<BuiltinCrawlFlow, CrawlFlowError> {
    let mut document: toml::Value =
        toml::from_str(document).map_err(|_| CrawlFlowError::InvalidDocument)?;
    let fields = document
        .as_table_mut()
        .ok_or(CrawlFlowError::InvalidDocument)?;
    let enabled = match fields.remove("enabled") {
        Some(toml::Value::Boolean(enabled)) => enabled,
        _ => return Err(CrawlFlowError::InvalidDocument),
    };
    let flow = document
        .try_into::<CrawlFlow>()
        .map_err(|_| CrawlFlowError::InvalidDocument)?;
    flow.validate()?;
    Ok(BuiltinCrawlFlow { flow, enabled })
}

impl CrawlFlow {
    pub fn from_toml(document: &str) -> Result<Self, CrawlFlowError> {
        let flow: Self = toml::from_str(document).map_err(|_| CrawlFlowError::InvalidDocument)?;
        flow.validate()?;
        Ok(flow)
    }

    pub fn from_json(document: &str) -> Result<Self, CrawlFlowError> {
        let flow: Self =
            serde_json::from_str(document).map_err(|_| CrawlFlowError::InvalidDocument)?;
        flow.validate()?;
        Ok(flow)
    }

    pub fn validate(&self) -> Result<(), FlowValidationError> {
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(FlowValidationError::new("id", "must match [a-z0-9-]{1,64}"));
        }
        if self.title.trim().is_empty() {
            return Err(FlowValidationError::new("title", "must not be empty"));
        }
        if self.allowed_hosts.is_empty()
            || self
                .allowed_hosts
                .iter()
                .any(|host| !valid_allowed_host(host))
        {
            return Err(FlowValidationError::new(
                "allowed_hosts",
                "must contain valid host names without schemes or ports",
            ));
        }
        if self.timezone.parse::<chrono_tz::Tz>().is_err() {
            return Err(FlowValidationError::new(
                "timezone",
                "must be a valid IANA time zone",
            ));
        }
        if let Some(schedule) = &self.schedule {
            parse_cron_schedule(schedule)?;
        }

        if self.crawl.seeds.is_empty() {
            return Err(FlowValidationError::new("crawl.seeds", "must not be empty"));
        }
        for seed in &self.crawl.seeds {
            validate_allowed_url("crawl.seeds", seed, &self.allowed_hosts)?;
        }
        match (&self.crawl.scope.url_prefix, self.crawl.scope.same_host) {
            (Some(prefix), None) => {
                validate_allowed_url("crawl.scope.url_prefix", prefix, &self.allowed_hosts)?;
            }
            (None, Some(true)) => {}
            _ => {
                return Err(FlowValidationError::new(
                    "crawl.scope",
                    "choose exactly one of same_host = true or url_prefix",
                ));
            }
        }
        if self.crawl.max_pages > 1_000 || self.crawl.max_pages == 0 {
            return Err(FlowValidationError::new(
                "crawl.max_pages",
                "must be between 1 and 1000",
            ));
        }
        if self.crawl.max_depth > 5 {
            return Err(FlowValidationError::new(
                "crawl.max_depth",
                "must not exceed 5",
            ));
        }
        if self.crawl.min_host_delay_ms < 1_000 {
            return Err(FlowValidationError::new(
                "crawl.min_host_delay_ms",
                "must be at least 1000",
            ));
        }
        if matches!(&self.crawl.render, RenderMode::WhenEmpty)
            && self.crawl.min_text_chars == Some(0)
        {
            return Err(FlowValidationError::new(
                "crawl.min_text_chars",
                "must be greater than zero",
            ));
        }

        validate_selector(
            "crawl.content_selector",
            self.crawl.content_selector.as_deref(),
        )?;

        let verify = self.auth.verify();
        if let Some(verify) = verify {
            validate_allowed_url("auth.verify.url", &verify.url, &self.allowed_hosts)?;
            // An unparsable selector would make every verification fail and invalidate the session.
            validate_selector(
                "auth.verify.logged_in_selector",
                verify.logged_in_selector.as_deref(),
            )?;
        }
        match &self.auth {
            AuthSpec::Header { header, .. } => {
                if !matches!(&self.crawl.render, RenderMode::Never) {
                    return Err(FlowValidationError::new(
                        "crawl.render",
                        "header authentication requires never",
                    ));
                }
                if http::HeaderName::from_bytes(header.as_bytes()).is_err() {
                    return Err(FlowValidationError::new(
                        "auth.header",
                        "must be a valid HTTP header name",
                    ));
                }
            }
            AuthSpec::CapturedCookies { login_url, .. } | AuthSpec::Form { login_url, .. } => {
                if let Some(url) = login_url {
                    validate_allowed_url("auth.login_url", url, &self.allowed_hosts)?;
                }
                if login_url.is_none()
                    && !verify
                        .and_then(|verify| verify.not_redirect_to.as_deref())
                        .is_some_and(|path| !path.trim().is_empty())
                {
                    return Err(FlowValidationError::new(
                        "auth.login_url",
                        "login_url or auth.verify.not_redirect_to is required",
                    ));
                }
            }
            AuthSpec::None { .. } => {}
        }
        Ok(())
    }

    pub fn to_crawl_spec(&self) -> CrawlSpec {
        let root = match (&self.crawl.scope.url_prefix, self.crawl.scope.same_host) {
            (Some(prefix), _) => ScopeRoot::UrlPrefix(prefix.clone()),
            _ => ScopeRoot::SameHost,
        };
        let mut exclude = self
            .crawl
            .exclude
            .iter()
            .cloned()
            .map(UrlPattern)
            .collect::<Vec<_>>();
        exclude.extend(
            DEFAULT_EXCLUDES
                .iter()
                .map(|pattern| UrlPattern((*pattern).into())),
        );

        let render = match &self.crawl.render {
            RenderMode::Never => RenderPolicy::Never,
            RenderMode::Always => RenderPolicy::Always,
            RenderMode::WhenEmpty => RenderPolicy::WhenEmpty {
                min_text_chars: self.crawl.min_text_chars.unwrap_or(DEFAULT_MIN_TEXT_CHARS),
            },
        };
        let mut login_urls = Vec::new();
        if let Some(url) = self.auth.login_url() {
            let mut url = url.clone();
            url.set_query(None);
            url.set_fragment(None);
            login_urls.push(UrlPattern(format!("{url}*")));
        }
        if let Some(path) = self
            .auth
            .verify()
            .and_then(|verify| verify.not_redirect_to.as_deref())
        {
            login_urls.push(UrlPattern(format!("*{}*", path.trim())));
        }

        CrawlSpec {
            seeds: self.crawl.seeds.clone(),
            scope: Scope { root, exclude },
            max_pages: self.crawl.max_pages,
            max_depth: self.crawl.max_depth,
            min_host_delay: Duration::from_millis(self.crawl.min_host_delay_ms),
            render,
            auth_check: AuthCheck {
                status_codes: vec![401, 403],
                login_urls,
            },
            obey_robots: self.crawl.obey_robots,
            content_selector: self.crawl.content_selector.clone(),
        }
    }
}

impl AuthSpec {
    fn verify(&self) -> Option<&VerifySpec> {
        match self {
            Self::None { verify }
            | Self::Header { verify, .. }
            | Self::CapturedCookies { verify, .. }
            | Self::Form { verify, .. } => verify.as_ref(),
        }
    }

    fn login_url(&self) -> Option<&Url> {
        match self {
            Self::CapturedCookies { login_url, .. } | Self::Form { login_url, .. } => {
                login_url.as_ref()
            }
            Self::None { .. } | Self::Header { .. } => None,
        }
    }
}

fn valid_allowed_host(host: &str) -> bool {
    if host.is_empty() || host.contains('/') || host.contains('@') {
        return false;
    }
    Url::parse(&format!("https://{host}/")).is_ok_and(|url| {
        url.host_str()
            .is_some_and(|parsed_host| host.eq_ignore_ascii_case(parsed_host))
            && url.port().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn validate_selector(
    field: &'static str,
    selector: Option<&str>,
) -> Result<(), FlowValidationError> {
    match selector {
        Some(selector) if scraper::Selector::parse(selector).is_err() => Err(
            FlowValidationError::new(field, "must be a valid CSS selector"),
        ),
        _ => Ok(()),
    }
}

fn validate_allowed_url(
    field: &'static str,
    url: &Url,
    allowed_hosts: &[String],
) -> Result<(), FlowValidationError> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.host_str().is_some_and(|url_host| {
            allowed_hosts
                .iter()
                .any(|host| host.eq_ignore_ascii_case(url_host))
        })
    {
        return Err(FlowValidationError::new(
            field,
            "must use http(s) and belong to allowed_hosts",
        ));
    }
    Ok(())
}

/// Parses five-field cron expressions used by Crawl Flow and the seconds-first forms accepted by
/// the `cron` crate. The crate does not accept the standard five-field form directly.
pub fn parse_cron_schedule(expression: &str) -> Result<Schedule, FlowValidationError> {
    let fields = expression.split_whitespace().count();
    let normalized = match fields {
        5 => format!("0 {expression}"),
        6 | 7 => expression.to_owned(),
        _ => {
            return Err(FlowValidationError::new(
                "schedule",
                "must be a valid cron expression",
            ));
        }
    };
    Schedule::from_str(&normalized)
        .map_err(|_| FlowValidationError::new("schedule", "must be a valid cron expression"))
}

#[cfg(test)]
mod tests;
