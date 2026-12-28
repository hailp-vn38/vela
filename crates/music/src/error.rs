#[derive(Clone, Debug)]
pub enum CatalogError {
    Offline,
    Unavailable,
    Api(String),
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => f.write_str("music catalog is offline"),
            Self::Unavailable => f.write_str("YouTube Music is unavailable in this region"),
            Self::Api(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for CatalogError {}
