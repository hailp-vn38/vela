//! Official sherpa-onnx CAM++ zh/en advanced model, release asset 198893102.
use std::path::{Path, PathBuf};

use crate::providers::assets::{
    Asset, AssetAcquirer, AssetError, ProviderAssetManager, ensure_asset, model_path, required,
};

pub const MODEL_REVISION: &str = "speaker-recongition-models-asset-198893102";
pub const DIRECTORY: &str = "Speaker/campplus-198893102";
pub const MODEL: Asset = Asset {
    path: "campplus.onnx",
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx",
};

pub struct CampPlusAssets;

impl ProviderAssetManager for CampPlusAssets {
    fn directory(&self) -> &'static str {
        DIRECTORY
    }

    fn ensure_into(&self, acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError> {
        ensure_assets_into(acquirer, root)
    }

    fn installed(&self, root: &Path) -> bool {
        required(root, MODEL.path).is_ok()
    }

    fn revision(&self) -> &'static str {
        MODEL_REVISION
    }
}

pub static ASSETS: CampPlusAssets = CampPlusAssets;

pub fn model_dir() -> PathBuf {
    model_path(DIRECTORY)
}

pub fn ensure_assets_into(acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError> {
    ensure_asset(acquirer, root, &MODEL).map(|_| ())
}

pub fn resolve_assets() -> Result<PathBuf, AssetError> {
    required(&model_dir(), MODEL.path)
}
