use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Scope {
    pub root: ScopeRoot,
    #[serde(default)]
    pub exclude: Vec<UrlPattern>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ScopeRoot {
    SameHost,
    UrlPrefix(Url),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UrlPattern(pub String);

pub fn normalize_url(url: &Url) -> Url {
    let mut normalized = url.clone();
    normalized.set_fragment(None);

    if let Some(query) = normalized.query().map(str::to_owned) {
        let mut pairs = normalized
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect::<Vec<_>>();
        pairs.sort();
        normalized.query_pairs_mut().clear().extend_pairs(pairs);
        if query.is_empty() {
            normalized.set_query(Some(""));
        }
    }

    normalized
}

impl Scope {
    pub(crate) fn allows(&self, url: &Url, seeds: &[Url]) -> bool {
        let supported_scheme = matches!(url.scheme(), "http" | "https");
        let in_root = match &self.root {
            ScopeRoot::SameHost => seeds.iter().any(|seed| {
                seed.host_str()
                    .zip(url.host_str())
                    .is_some_and(|(left, right)| left.eq_ignore_ascii_case(right))
            }),
            ScopeRoot::UrlPrefix(root) => {
                same_origin(root, url) && path_has_prefix(root.path(), url.path())
            }
        };

        supported_scheme && in_root && !self.exclude.iter().any(|pattern| pattern.matches(url))
    }
}

impl UrlPattern {
    pub(crate) fn matches(&self, url: &Url) -> bool {
        glob_matches(&self.0, normalize_url(url).as_str())
    }
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
}

fn path_has_prefix(prefix: &str, path: &str) -> bool {
    if prefix == "/" || prefix.is_empty() {
        return true;
    }
    let prefix = prefix.trim_end_matches('/');
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    let (mut p, mut v, mut star, mut retry) = (0, 0, None, 0);

    while v < value.len() {
        if p < pattern.len() && pattern[p] == value[v] {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            retry = v;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            retry += 1;
            v = retry;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}
