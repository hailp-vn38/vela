use serde_json::json;

use crate::config::RuntimeConfig;

use crate::providers::factory_support::effective_local_config;

#[test]
fn deployment_owned_runtime_settings_are_applied_without_overwriting_vieneu_model() {
    let mut runtime = RuntimeConfig::default();
    runtime.onnx.threads.insert("vieneu".into(), 6);
    runtime.chillaudio.ws_url = url::Url::parse("wss://chill.example.test/provider").unwrap();
    runtime.chillaudio.timeout_ms = 12_345;
    runtime.edge_tts.ws_url = url::Url::parse("wss://edge.example.test/provider").unwrap();
    runtime.edge_tts.trusted_client_token = "deployment-token".into();
    runtime.edge_tts.sec_ms_gec_version = "deployment-gec-version".into();
    runtime.edge_tts.timeout_ms = 54_321;

    let chillaudio =
        effective_local_config("chillaudio_ws", json!({"voice":"alloy"}), &runtime).unwrap();
    assert_eq!(chillaudio["voice"], "alloy");
    assert_eq!(chillaudio["ws_url"], "wss://chill.example.test/provider");
    assert_eq!(chillaudio["timeout_ms"], 12_345);

    let edge = effective_local_config("edge_tts", json!({"voice":"vi-VN-HoaiMyNeural"}), &runtime)
        .unwrap();
    assert_eq!(edge["voice"], "vi-VN-HoaiMyNeural");
    assert_eq!(edge["ws_url"], "wss://edge.example.test/provider");
    assert_eq!(edge["trusted_client_token"], "deployment-token");
    assert_eq!(edge["sec_ms_gec_version"], "deployment-gec-version");
    assert_eq!(edge["timeout_ms"], 54_321);

    let configured_vieneu = effective_local_config(
        "vieneu",
        json!({"model":"vieneu_v3_nano_fp32","voice":"minh_quan"}),
        &runtime,
    )
    .unwrap();
    assert_eq!(configured_vieneu["model"], "vieneu_v3_nano_fp32");
    assert_eq!(configured_vieneu["num_threads"], 6);

    let default_vieneu = effective_local_config("vieneu", json!({}), &runtime).unwrap();
    assert_eq!(default_vieneu["model"], "vieneu_v3_turbo_fp32");
    assert_eq!(default_vieneu["num_threads"], 6);
}
