//! A PATCH field that tells an absent key apart from an explicit `null`.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(untagged)]
pub enum Patch<T> {
    Clear(Option<T>),
    #[default]
    Absent,
}

impl<T> Patch<T> {
    pub fn value(self) -> Option<Option<T>> {
        match self {
            Self::Absent => None,
            Self::Clear(v) => Some(v),
        }
    }
}
