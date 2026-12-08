use std::path::{Path, PathBuf};

/// Configuration for the news database and its outgoing HTTP requests.
#[derive(Debug, Clone)]
pub struct NewsConfig {
    pub db_path: PathBuf,
    pub user_agent: String,
    pub allow_private_hosts: bool,
}

impl NewsConfig {
    pub fn new(db_path: impl AsRef<Path>) -> Self {
        Self {
            db_path: db_path.as_ref().to_path_buf(),
            user_agent: format!("NewsHub/{}", env!("CARGO_PKG_VERSION")),
            allow_private_hosts: false,
        }
    }

    pub fn with_allow_private_hosts(mut self, allow: bool) -> Self {
        self.allow_private_hosts = allow;
        self
    }

    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }
}
