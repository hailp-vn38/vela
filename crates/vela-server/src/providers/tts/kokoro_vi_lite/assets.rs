//! Provider-owned model assets for Kokoro Vietnamese Lite (`loanhviet/Kokoro-Vietnamese-Lite`).
//!
//! Voices are embedded in the graph and selected by index, so there are no voicepack files. The
//! SEA-G2P dictionary is the same pinned file VieNeu uses; each adapter keeps its own copy so
//! neither depends on the other being installed.

use std::path::{Path, PathBuf};

use crate::providers::assets::{
    Asset, AssetAcquirer, AssetError, ProviderAssetManager, ensure_asset, model_path, required,
};

/// Pinned upstream revision.
pub const MODEL_REVISION: &str = "a4c4cfefa8caf35aaaeb5ec628be996858df2121";

macro_rules! model_asset {
    ($name:literal) => {
        Asset {
            path: $name,
            url: concat!(
                "https://huggingface.co/loanhviet/Kokoro-Vietnamese-Lite/resolve/",
                "a4c4cfefa8caf35aaaeb5ec628be996858df2121/",
                $name
            ),
        }
    };
}

pub const CORE_ASSETS: &[Asset] = &[
    model_asset!("kokoro_vi_lite.onnx"),
    model_asset!("config.json"),
    model_asset!("LICENSE"),
    model_asset!("NOTICE"),
    Asset {
        path: "sea_g2p.bin",
        url: concat!(
            "https://raw.githubusercontent.com/pnnbao97/sea-g2p/",
            "e825173f235d08ea19315b2b279fb11153b44cea",
            "/python/sea_g2p/sea_g2p.bin"
        ),
    },
];

/// One voice embedded in the graph. `index` is the value of the model's `voice` input.
#[derive(Clone, Copy, Debug)]
pub struct PresetVoice {
    pub id: &'static str,
    pub name: &'static str,
    pub index: i64,
}

pub const DEFAULT_VOICE: &str = "diem_trinh";
pub const VOICES: &[PresetVoice] = &[
    PresetVoice {
        id: "diem_trinh",
        name: "Diem Trinh",
        index: 0,
    },
    PresetVoice {
        id: "duc_duy",
        name: "Duc Duy",
        index: 1,
    },
];

pub fn voice_index(id: &str) -> Option<i64> {
    VOICES
        .iter()
        .find(|voice| voice.id == id)
        .map(|voice| voice.index)
}

#[derive(Clone, Debug)]
pub struct KokoroViLiteAssets {
    pub model: PathBuf,
    pub config: PathBuf,
    pub g2p_dictionary: PathBuf,
}

pub const DIRECTORY: &str = "TTS/kokoro_vi_lite";

pub fn model_dir() -> PathBuf {
    model_path(DIRECTORY)
}

pub struct KokoroViLiteAssetManager;

impl ProviderAssetManager for KokoroViLiteAssetManager {
    fn directory(&self) -> &'static str {
        DIRECTORY
    }

    fn ensure_into(&self, acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError> {
        ensure_assets_into(acquirer, root)
    }

    fn installed(&self, root: &Path) -> bool {
        resolve_assets_from(root).is_ok()
    }

    fn revision(&self) -> &'static str {
        MODEL_REVISION
    }
}

static ASSET_MANAGER: KokoroViLiteAssetManager = KokoroViLiteAssetManager;
pub static ASSETS: &KokoroViLiteAssetManager = &ASSET_MANAGER;

pub fn ensure_assets_into(acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError> {
    for asset in CORE_ASSETS {
        ensure_asset(acquirer, root, asset)?;
    }
    Ok(())
}

pub fn resolve_assets_from(root: &Path) -> Result<KokoroViLiteAssets, AssetError> {
    Ok(KokoroViLiteAssets {
        model: required(root, "kokoro_vi_lite.onnx")?,
        config: required(root, "config.json")?,
        g2p_dictionary: required(root, "sea_g2p.bin")?,
    })
}

pub fn resolve_assets() -> Result<KokoroViLiteAssets, AssetError> {
    resolve_assets_from(&model_dir())
}
