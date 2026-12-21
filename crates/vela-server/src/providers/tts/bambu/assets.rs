//! Provider-owned model assets for Bambu Breeze (`Achilles822/bambu-breeze`).
//!
//! Only the inference graphs are fetched: PL-BERT and the synthesizer (ONNX, fp32). The optional
//! style-diffusion graph and the PyTorch checkpoints are not used. Each voice is one 256-value
//! style vector. The symbol table and Kokoro vocabulary define the token ids the model reads.

use std::path::{Path, PathBuf};

use crate::providers::assets::{
    Asset, AssetAcquirer, AssetError, ProviderAssetManager, ensure_asset, model_path, required,
};

/// Pinned upstream revision.
pub const MODEL_REVISION: &str = "db9fc4d826f3bbd007eb2c563f3cf4b4c922fb68";

macro_rules! model_asset {
    ($path:literal, $remote:literal) => {
        Asset {
            path: $path,
            url: concat!(
                "https://huggingface.co/Achilles822/bambu-breeze/resolve/",
                "db9fc4d826f3bbd007eb2c563f3cf4b4c922fb68/",
                $remote
            ),
        }
    };
    ($path:literal) => {
        model_asset!($path, $path)
    };
}

pub const BERT: &str = "onnx/bambu_bert.onnx";
pub const SYNTH: &str = "onnx/bambu_synth.onnx";
pub const KOKORO_CONFIG: &str = "kokoro_config.json";
pub const SYMBOLS: &str = "symbols_v3.json";
pub const G2P_DICTIONARY: &str = "sea_g2p.bin";

pub const CORE_ASSETS: &[Asset] = &[
    model_asset!("onnx/bambu_bert.onnx"),
    model_asset!("onnx/bambu_synth.onnx"),
    model_asset!("kokoro_config.json", "code/may_kokoro/kokoro_config.json"),
    model_asset!(
        "symbols_v3.json",
        "code/src/mirent_voice/text/symbols_v3.json"
    ),
    model_asset!("voices/vi_nu2_bac.npy"),
    model_asset!("voices/vi_nu1_bac.npy"),
    model_asset!("voices/vi_nu4_bac.npy"),
    model_asset!("voices/vi_nu6_nam.npy"),
    model_asset!("voices/vi_nam1_bac.npy"),
    model_asset!("voices/vi_nam2_bac.npy"),
    model_asset!("voices/vi_nam4_bac.npy"),
    model_asset!("voices/vi_nam10_bac.npy"),
    model_asset!("voices/vi_nam7_nam.npy"),
    model_asset!("voices/vi_nam8_nam.npy"),
    Asset {
        path: "sea_g2p.bin",
        url: concat!(
            "https://raw.githubusercontent.com/pnnbao97/sea-g2p/",
            "e825173f235d08ea19315b2b279fb11153b44cea",
            "/python/sea_g2p/sea_g2p.bin"
        ),
    },
];

/// One voice: a style vector file `voices/<id>.npy`.
#[derive(Clone, Copy, Debug)]
pub struct PresetVoice {
    pub id: &'static str,
    pub name: &'static str,
}

const fn voice(id: &'static str, name: &'static str) -> PresetVoice {
    PresetVoice { id, name }
}

pub const DEFAULT_VOICE: &str = "vi_nu2_bac";
pub const VOICES: &[PresetVoice] = &[
    voice("vi_nu2_bac", "An Nhiên (nữ, Bắc)"),
    voice("vi_nu1_bac", "Bảo Ngọc (nữ, Bắc)"),
    voice("vi_nu4_bac", "Khánh Linh (nữ, Bắc)"),
    voice("vi_nu6_nam", "Tường Vy (nữ, Nam)"),
    voice("vi_nam1_bac", "Nhật Minh (nam, Bắc)"),
    voice("vi_nam2_bac", "Gia Huy (nam, Bắc)"),
    voice("vi_nam4_bac", "Thanh Phong (nam, Bắc)"),
    voice("vi_nam10_bac", "Hoàng Long (nam, Bắc)"),
    voice("vi_nam7_nam", "Anh Khoa (nam, Nam)"),
    voice("vi_nam8_nam", "Tuấn Kiệt (nam, Nam)"),
];

pub fn is_voice(id: &str) -> bool {
    VOICES.iter().any(|voice| voice.id == id)
}

#[derive(Clone, Debug)]
pub struct BambuAssets {
    pub root: PathBuf,
    pub bert: PathBuf,
    pub synth: PathBuf,
    pub kokoro_config: PathBuf,
    pub symbols: PathBuf,
    pub g2p_dictionary: PathBuf,
}

impl BambuAssets {
    pub fn voice(&self, id: &str) -> PathBuf {
        self.root.join("voices").join(format!("{id}.npy"))
    }
}

pub const DIRECTORY: &str = "TTS/bambu";

pub fn model_dir() -> PathBuf {
    model_path(DIRECTORY)
}

pub struct BambuAssetManager;

impl ProviderAssetManager for BambuAssetManager {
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

static ASSET_MANAGER: BambuAssetManager = BambuAssetManager;
pub static ASSETS: &BambuAssetManager = &ASSET_MANAGER;

pub fn ensure_assets_into(acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError> {
    for asset in CORE_ASSETS {
        ensure_asset(acquirer, root, asset)?;
    }
    Ok(())
}

pub fn resolve_assets_from(root: &Path) -> Result<BambuAssets, AssetError> {
    for voice in VOICES {
        required(root, &format!("voices/{}.npy", voice.id))?;
    }
    Ok(BambuAssets {
        root: root.to_path_buf(),
        bert: required(root, BERT)?,
        synth: required(root, SYNTH)?,
        kokoro_config: required(root, KOKORO_CONFIG)?,
        symbols: required(root, SYMBOLS)?,
        g2p_dictionary: required(root, G2P_DICTIONARY)?,
    })
}

pub fn resolve_assets() -> Result<BambuAssets, AssetError> {
    resolve_assets_from(&model_dir())
}
