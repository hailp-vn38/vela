//! ChillAudio speech recognition over the HTTP common-task API, without a credential.
//! Each utterance is uploaded as a WAV file once the session finishes.

pub(crate) mod config;
pub mod descriptor;
pub(crate) mod factory;
mod provider;
