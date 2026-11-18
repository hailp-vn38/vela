//! Local streaming VAD based on the Silero ONNX graph.

pub mod assets;
pub mod descriptor;
pub(crate) mod factory;
mod local;
pub(crate) mod provider;
mod validation;

pub use descriptor::{DESCRIPTOR, REGISTRATION};
pub use provider::verify_onnx_runtime;
pub(crate) use provider::{LoadedSileroVad, UnavailableVad, initialize_ort, onnx_session_builder};
pub use provider::configure_onnx_threading;
pub(crate) use validation::validate_config;
