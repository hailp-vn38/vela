use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use vela_server::{
    config::{AppConfig, RuntimeConfig},
    providers::{
        AdapterFactory, ProviderLoadError, ProviderType, compiled_provider_adapter_registry,
        configured_physical_replicas, local_model_identity,
    },
};

#[test]
fn registry_exposes_only_adapters_compiled_into_the_binary() {
    let registry = compiled_provider_adapter_registry();
    assert_eq!(
        registry.vad_factory("silero_onnx").unwrap().adapter(),
        "silero_onnx"
    );
    assert_eq!(
        registry.asr_factory("zipformer_sherpa").unwrap().adapter(),
        "zipformer_sherpa"
    );
    assert_eq!(
        registry
            .asr_factory("gipformer_sherpa_offline")
            .unwrap()
            .adapter(),
        "gipformer_sherpa_offline"
    );
    assert_eq!(
        registry
            .asr_factory("sensevoice_sherpa_offline")
            .unwrap()
            .adapter(),
        "sensevoice_sherpa_offline"
    );
    assert_eq!(registry.llm_factory("openai").unwrap().adapter(), "openai");
    assert!(registry.llm_factory("llm_gateway").is_err());
    assert_eq!(
        registry.tts_factory("zerotts_onnx").unwrap().adapter(),
        "zerotts_onnx"
    );
    assert_eq!(
        registry.tts_factory("chillaudio_ws").unwrap().adapter(),
        "chillaudio_ws"
    );
    assert_eq!(
        registry.tts_factory("edge_tts").unwrap().adapter(),
        "edge_tts"
    );
    assert_eq!(
        registry.tts_factory("kokoro_vi_onnx").unwrap().adapter(),
        "kokoro_vi_onnx"
    );
    assert_eq!(
        registry
            .tts_factory("kokoro_vi_lite_onnx")
            .unwrap()
            .adapter(),
        "kokoro_vi_lite_onnx"
    );
    assert_eq!(
        registry.tts_factory("vifasttts_onnx").unwrap().adapter(),
        "vifasttts_onnx"
    );
    assert!(registry.tts_factory("http_tts").is_err());
}

#[test]
fn catalog_config_keeps_secrets_redacted_and_options_scoped_to_each_instance() {
    let config: vela_server::config::DeclaredProviders = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:8000"
public_ws_url = "ws://127.0.0.1:8000/voice/v1/"
[provider_defaults]
vad = "vad"
asr = "asr"
llm = "llm"
tts = "tts"
[providers.vad.instances.vad]
adapter = "silero_onnx"
[providers.asr.instances.asr]
adapter = "zipformer_sherpa"
[providers.llm.instances.llm]
adapter = "openai"
api_key = "secret-do-not-log"
model = "gpt-test"
[providers.tts.instances.tts]
adapter = "chillaudio_ws"
token = "secret-do-not-log"
"#,
    )
    .unwrap();
    assert_eq!(config.providers.llm.instances["llm"].adapter(), "openai");
    assert_eq!(
        config.providers.tts.instances["tts"].adapter(),
        "chillaudio_ws"
    );
    assert!(!format!("{config:?}").contains("secret-do-not-log"));
}

#[test]
fn admin_adapter_descriptors_are_bounded_unique_and_cover_the_active_tts_adapters() {
    let descriptors: Vec<_> = compiled_provider_adapter_registry().list(None).collect();
    let adapters: HashSet<_> = descriptors
        .iter()
        .map(|descriptor| descriptor.adapter)
        .collect();
    assert_eq!(adapters.len(), descriptors.len());
    assert!(adapters.contains("zerotts_onnx"));
    assert!(adapters.contains("chillaudio_ws"));
    assert!(adapters.contains("edge_tts"));
    assert!(adapters.contains("kokoro_vi_onnx"));
    assert!(adapters.contains("kokoro_vi_lite_onnx"));
    assert!(adapters.contains("vifasttts_onnx"));
    assert!(adapters.contains("bambu_onnx"));
    let factory_adapters: HashSet<_> = compiled_provider_adapter_registry()
        .admin_adapters()
        .map(|(_, adapter)| adapter)
        .collect();
    assert_eq!(adapters, factory_adapters);

    for descriptor in descriptors {
        assert!(descriptor.adapter.len() <= 64);
        assert!(descriptor.display_name.len() <= 128);
        assert!(descriptor.description.len() <= 2_048);
        assert!(descriptor.config_schema.fields.len() <= 64);
        let keys: HashSet<_> = descriptor
            .config_schema
            .fields
            .iter()
            .map(|field| field.key)
            .collect();
        assert_eq!(keys.len(), descriptor.config_schema.fields.len());
        let models = descriptor.capabilities.models.unwrap_or(&[]);
        assert!(models.len() <= 128);
        for model in models {
            assert!(model.id.len() <= 128);
            assert!(model.name.len() <= 128);
            assert!(
                model
                    .description
                    .is_none_or(|description| description.len() <= 2_048)
            );
        }
        let languages = descriptor.capabilities.languages.unwrap_or(&[]);
        assert!(languages.len() <= 256);
        for language in languages {
            assert!(language.id.len() <= 32);
            assert!(language.name.len() <= 128);
        }
        let voices = descriptor.capabilities.voices.unwrap_or(&[]);
        assert!(voices.len() <= 512);
        for voice in voices {
            assert!(voice.id.len() <= 128);
            assert!(voice.name.len() <= 128);
            assert!(
                voice
                    .model
                    .is_none_or(|model| models.iter().any(|item| item.id == model))
            );
            assert!(
                voice
                    .languages
                    .iter()
                    .all(|language| languages.iter().any(|item| item.id == *language))
            );
        }
        let registry = compiled_provider_adapter_registry();
        match descriptor.provider_type {
            ProviderType::Vad => assert!(registry.vad_factory(descriptor.adapter).is_ok()),
            ProviderType::Asr => assert!(registry.asr_factory(descriptor.adapter).is_ok()),
            ProviderType::Llm => assert!(registry.llm_factory(descriptor.adapter).is_ok()),
            ProviderType::Tts => assert!(registry.tts_factory(descriptor.adapter).is_ok()),
            ProviderType::Speaker => panic!("Speaker adapters stay outside the primary registry"),
        }
    }
}

#[test]
fn every_registered_tts_adapter_has_a_typed_instance_config_variant() {
    // The adapter name lives in three places: the descriptor, the serde rename on
    // `TtsInstanceConfig`, and its `adapter()` match arm. This pins the registry to the serde
    // side so a registered adapter cannot silently miss its typed configuration variant.
    for descriptor in compiled_provider_adapter_registry().list(Some(ProviderType::Tts)) {
        let raw = serde_json::json!({ "adapter": descriptor.adapter });
        if let Err(error) = serde_json::from_value::<vela_server::config::TtsInstanceConfig>(raw) {
            let message = error.to_string();
            assert!(
                !message.contains("unknown variant"),
                "TTS adapter `{}` has no TtsInstanceConfig variant: {message}",
                descriptor.adapter
            );
        }
    }
}

#[test]
fn every_registration_factory_matches_its_provider_kind_and_adapter() {
    let registry = compiled_provider_adapter_registry();
    assert!(registry.get("campplus_sherpa").is_none());
    #[cfg(feature = "qualification-providers")]
    assert!(registry.get("qualification_speaker").is_none());

    for descriptor in registry.list(None) {
        let registration = registry
            .registration(descriptor.adapter)
            .expect("listed descriptor must have a registration");
        let registered_adapter = match (descriptor.provider_type, registration.factory) {
            (ProviderType::Vad, AdapterFactory::Vad(factory)) => {
                assert_eq!(
                    registry.vad_factory(descriptor.adapter).unwrap().adapter(),
                    descriptor.adapter
                );
                factory.adapter()
            }
            (ProviderType::Asr, AdapterFactory::Asr(factory)) => {
                assert_eq!(
                    registry.asr_factory(descriptor.adapter).unwrap().adapter(),
                    descriptor.adapter
                );
                factory.adapter()
            }
            (ProviderType::Llm, AdapterFactory::Llm(factory)) => {
                assert_eq!(
                    registry.llm_factory(descriptor.adapter).unwrap().adapter(),
                    descriptor.adapter
                );
                factory.adapter()
            }
            (ProviderType::Tts, AdapterFactory::Tts(factory)) => {
                assert_eq!(
                    registry.tts_factory(descriptor.adapter).unwrap().adapter(),
                    descriptor.adapter
                );
                factory.adapter()
            }
            (kind, _) => panic!(
                "registration factory for {} does not match {kind:?}",
                descriptor.adapter
            ),
        };
        assert_eq!(
            registered_adapter, descriptor.adapter,
            "factory adapter does not match descriptor for {}",
            descriptor.adapter
        );
    }

    assert!(matches!(
        registry.vad_factory("openai"),
        Err(ProviderLoadError::UnsupportedAdapter {
            kind: "VAD",
            adapter
        }) if adapter == "openai"
    ));
    assert!(matches!(
        registry.asr_factory("missing_adapter"),
        Err(ProviderLoadError::UnsupportedAdapter {
            kind: "ASR",
            adapter
        }) if adapter == "missing_adapter"
    ));
    assert!(matches!(
        registry.llm_factory("missing_adapter"),
        Err(ProviderLoadError::UnsupportedAdapter {
            kind: "LLM",
            adapter
        }) if adapter == "missing_adapter"
    ));
    assert!(matches!(
        registry.tts_factory("missing_adapter"),
        Err(ProviderLoadError::UnsupportedAdapter {
            kind: "TTS",
            adapter
        }) if adapter == "missing_adapter"
    ));
}

#[test]
fn tts_adapter_names_are_confined_to_adapter_owned_sources() {
    let tts_adapters: HashSet<_> = compiled_provider_adapter_registry()
        .list(None)
        .filter(|descriptor| descriptor.provider_type == ProviderType::Tts)
        .map(|descriptor| descriptor.adapter)
        .collect();
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = Vec::new();
    collect_rust_sources(&source_root, &mut sources);
    sources.sort();

    let mut violations = Vec::new();
    for path in sources {
        let relative_path = path
            .strip_prefix(&source_root)
            .expect("source path must be under the server src directory");
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let test_only_lines = test_only_module_lines(&source);
        for (index, line) in source.lines().enumerate() {
            if test_only_lines.contains(&(index + 1)) {
                continue;
            }
            for adapter in &tts_adapters {
                if line.contains(&format!("\"{adapter}\""))
                    && !is_allowed_tts_source(relative_path, adapter)
                {
                    violations.push(format!("{}:{}", relative_path.display(), index + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "TTS adapter names must stay in their adapter module, providers/registry.rs, config/providers.rs, or test-only code; found:\n{}",
        violations.join("\n")
    );
}

fn collect_rust_sources(directory: &Path, sources: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.expect("directory entry should be readable");
        let path = entry.path();
        if path.is_dir() {
            collect_rust_sources(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
}

fn is_allowed_tts_source(relative_path: &Path, adapter: &str) -> bool {
    let path_text = relative_path.to_string_lossy();
    if path_text == "providers/registry.rs" || path_text == "config/providers.rs" {
        return true;
    }

    let components: Vec<_> = relative_path
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect();
    if components.contains(&"tests")
        || components
            .last()
            .is_some_and(|file| *file == "tests.rs" || file.starts_with("tests"))
    {
        return true;
    }

    components.len() >= 4
        && components[0..2] == ["providers", "tts"]
        && tts_adapter_owner(adapter) == Some(components[2])
}

fn tts_adapter_owner(adapter: &str) -> Option<&'static str> {
    match adapter {
        "zerotts_onnx" => Some("zerotts"),
        "chillaudio_ws" => Some("chillaudio"),
        "chillaudio_task_tts" => Some("chillaudio_task"),
        "edge_tts" => Some("edge_tts"),
        "vieneu" => Some("vieneu"),
        "kokoro_vi_onnx" => Some("kokoro_vi"),
        "kokoro_vi_lite_onnx" => Some("kokoro_vi_lite"),
        "vifasttts_onnx" => Some("vifasttts"),
        "bambu_onnx" => Some("bambu"),
        "qualification_tts" => Some("qualification_tts"),
        _ => None,
    }
}

fn test_only_module_lines(source: &str) -> HashSet<usize> {
    let code = mask_rust_comments_and_literals(source);
    let lines: Vec<_> = code.lines().collect();
    let mut test_only_lines = HashSet::new();

    for (index, line) in lines.iter().enumerate() {
        if !line.contains("#[cfg(test)]") {
            continue;
        }
        test_only_lines.insert(index + 1);

        let module_line = if line.contains("mod ") && line.contains('{') {
            Some(index)
        } else {
            lines.iter().enumerate().skip(index + 1).take(4).find_map(
                |(module_index, candidate)| {
                    let candidate = candidate.trim();
                    (candidate.contains("mod ") && !candidate.starts_with("//"))
                        .then_some(module_index)
                },
            )
        };
        let Some(module_line) = module_line else {
            continue;
        };
        let module_end = module_line + 4.min(lines.len() - module_line - 1);
        if !lines[module_line..=module_end]
            .iter()
            .any(|candidate| candidate.contains('{'))
        {
            continue;
        }

        let mut depth = 0isize;
        let mut opened = false;
        for (line_index, module_source_line) in lines.iter().enumerate().skip(module_line) {
            depth += module_source_line.matches('{').count() as isize;
            depth -= module_source_line.matches('}').count() as isize;
            opened |= module_source_line.contains('{');
            if opened {
                test_only_lines.insert(line_index + 1);
            }
            if opened && depth == 0 {
                break;
            }
        }
    }

    test_only_lines
}

fn mask_rust_comments_and_literals(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut masked = bytes.to_vec();
    let mut cursor = 0;

    while cursor < bytes.len() {
        let end = if bytes[cursor..].starts_with(b"//") {
            let mut end = cursor + 2;
            while end < bytes.len() && bytes[end] != b'\n' {
                end += 1;
            }
            Some(end)
        } else if bytes[cursor..].starts_with(b"/*") {
            Some(block_comment_end(bytes, cursor))
        } else if let Some(end) = raw_string_end(bytes, cursor) {
            Some(end)
        } else if let Some(end) = quoted_string_end(bytes, cursor) {
            Some(end)
        } else {
            character_literal_end(bytes, cursor)
        };

        if let Some(end) = end {
            for byte in &mut masked[cursor..end] {
                if !matches!(*byte, b'\n' | b'\r') {
                    *byte = b' ';
                }
            }
            cursor = end;
        } else {
            cursor += utf8_char_width(bytes[cursor]);
        }
    }

    String::from_utf8(masked).expect("masking preserves valid UTF-8")
}

fn block_comment_end(source: &[u8], start: usize) -> usize {
    let mut depth = 1usize;
    let mut cursor = start + 2;
    while cursor < source.len() && depth > 0 {
        if source[cursor..].starts_with(b"/*") {
            depth += 1;
            cursor += 2;
        } else if source[cursor..].starts_with(b"*/") {
            depth -= 1;
            cursor += 2;
        } else {
            cursor += utf8_char_width(source[cursor]);
        }
    }
    cursor
}

fn raw_string_end(source: &[u8], start: usize) -> Option<usize> {
    let raw_start = if source.get(start) == Some(&b'r') {
        start
    } else if matches!(source.get(start), Some(b'b' | b'c')) && source.get(start + 1) == Some(&b'r')
    {
        start + 1
    } else {
        return None;
    };

    let mut quote = raw_start + 1;
    while source.get(quote) == Some(&b'#') {
        quote += 1;
    }
    if source.get(quote) != Some(&b'"') {
        return None;
    }
    let hashes = quote - raw_start - 1;
    let mut cursor = quote + 1;
    while cursor < source.len() {
        if source[cursor] == b'"'
            && source
                .get(cursor + 1..cursor + 1 + hashes)
                .is_some_and(|suffix| suffix.iter().all(|byte| *byte == b'#'))
        {
            return Some(cursor + 1 + hashes);
        }
        cursor += utf8_char_width(source[cursor]);
    }
    Some(source.len())
}

fn quoted_string_end(source: &[u8], start: usize) -> Option<usize> {
    let quote = if source.get(start) == Some(&b'"') {
        start
    } else if matches!(source.get(start), Some(b'b' | b'c')) && source.get(start + 1) == Some(&b'"')
    {
        start + 1
    } else {
        return None;
    };

    let mut cursor = quote + 1;
    while cursor < source.len() {
        match source[cursor] {
            b'\\' => cursor = (cursor + 2).min(source.len()),
            b'"' => return Some(cursor + 1),
            _ => cursor += utf8_char_width(source[cursor]),
        }
    }
    Some(source.len())
}

fn character_literal_end(source: &[u8], start: usize) -> Option<usize> {
    let quote = if source.get(start) == Some(&b'\'') {
        start
    } else if source.get(start) == Some(&b'b') && source.get(start + 1) == Some(&b'\'') {
        start + 1
    } else {
        return None;
    };

    let mut cursor = quote + 1;
    match source.get(cursor).copied()? {
        b'\\' => cursor = escaped_character_end(source, cursor)?,
        b'\n' | b'\r' | b'\'' => return None,
        byte => cursor += utf8_char_width(byte),
    }
    (source.get(cursor) == Some(&b'\'')).then_some(cursor + 1)
}

fn escaped_character_end(source: &[u8], escape: usize) -> Option<usize> {
    let kind = *source.get(escape + 1)?;
    match kind {
        b'n' | b'r' | b't' | b'0' | b'\\' | b'\'' | b'"' => Some(escape + 2),
        b'x' if source
            .get(escape + 2..escape + 4)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit)) =>
        {
            Some(escape + 4)
        }
        b'u' if source.get(escape + 2) == Some(&b'{') => {
            let closing = source[escape + 3..].iter().position(|byte| *byte == b'}')? + escape + 3;
            Some(closing + 1)
        }
        _ => None,
    }
}

fn utf8_char_width(first_byte: u8) -> usize {
    match first_byte {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

#[test]
fn tts_adapter_source_allowlist_matches_the_owning_module() {
    assert!(is_allowed_tts_source(
        Path::new("providers/tts/zerotts/factory.rs"),
        "zerotts_onnx"
    ));
    assert!(!is_allowed_tts_source(
        Path::new("providers/tts/zerotts/factory.rs"),
        "edge_tts"
    ));
    assert!(is_allowed_tts_source(
        Path::new("providers/registry.rs"),
        "edge_tts"
    ));
    assert!(is_allowed_tts_source(
        Path::new("services/task_flow/tests_media.rs"),
        "edge_tts"
    ));
}

#[test]
fn test_only_module_lines_ignore_braces_in_literals_and_comments() {
    let source = r###"#[cfg(test)]
mod tests {
    const OPEN_BRACE: &str = "{";
    const RAW_BRACE: &str = r#"{"#;
    const CHAR_BRACE: char = '{';
    // A line-comment brace must not change the module depth: {
    /* Nor may nested block-comment braces: { /* } */ { */
}
fn production() {
    let adapter = "edge_tts";
}
"###;
    let production_adapter_line = source
        .lines()
        .position(|line| line.contains("let adapter = \"edge_tts\""))
        .expect("production adapter line should exist")
        + 1;

    let test_only_lines = test_only_module_lines(source);

    assert!(test_only_lines.contains(&3));
    assert!(test_only_lines.contains(&4));
    assert!(test_only_lines.contains(&5));
    assert!(!test_only_lines.contains(&production_adapter_line));
}

#[test]
fn silero_factory_resolves_logical_vad_timing_from_its_config() {
    let factory = compiled_provider_adapter_registry()
        .vad_factory("silero_onnx")
        .expect("Silero VAD factory is registered");
    let (segmenter, pre_roll_samples) = factory
        .logical_timing(
            r#"{"speech_threshold":0.7,"exit_threshold":0.4,"min_speech_ms":250,"end_silence_ms":800,"pre_roll_ms":100}"#,
        )
        .expect("Silero owns logical timing for its configured VAD");

    assert_eq!(segmenter.speech_threshold, 0.7);
    assert_eq!(segmenter.exit_threshold, 0.4);
    assert_eq!(segmenter.min_speech_samples, 4_000);
    assert_eq!(segmenter.end_silence_samples, 12_800);
    assert_eq!(pre_roll_samples, 1_600);
}

#[test]
fn registered_adapters_expose_credentials_only_for_authenticated_remote_providers() {
    let registry = compiled_provider_adapter_registry();
    let descriptors: Vec<_> = registry.list(None).collect();
    let expected_credential_adapters = HashSet::from(["openai", "chillaudio_ws"]);

    for descriptor in descriptors {
        let expected = expected_credential_adapters.contains(descriptor.adapter);
        let resolved = vela_server::services::task_flow::agent_settings::ResolvedLlmProvider {
            provider_ref: format!("registered:{}", descriptor.adapter),
            name: descriptor.display_name.to_owned(),
            source: "test",
            adapter: descriptor.adapter.to_owned(),
            model: String::new(),
            base_url: String::new(),
            api_key: None,
            timeout_ms: 1_000,
            timeout_profile: None,
            first_byte_ms: None,
            idle_ms: None,
            max_total_ms: None,
            max_tokens: 1,
            context_limit_tokens: 1,
            reasoning_effort: None,
            temperature_percent: None,
            tags: Vec::new(),
            gateway_model: None,
        };
        assert_eq!(
            registry
                .registration(descriptor.adapter)
                .expect("listed adapter must have a registration")
                .supports_credential,
            expected,
            "unexpected registration credential support for {}",
            descriptor.adapter
        );
        assert_eq!(
            resolved.is_tts_adapter(),
            descriptor.provider_type == ProviderType::Tts,
            "unexpected TTS classification for {}",
            descriptor.adapter
        );
        assert_eq!(
            resolved.is_asr_adapter(),
            descriptor.provider_type == ProviderType::Asr,
            "unexpected ASR classification for {}",
            descriptor.adapter
        );
        if matches!(
            descriptor.provider_type,
            ProviderType::Tts | ProviderType::Asr
        ) {
            assert_eq!(
                resolved.requires_api_key(),
                descriptor.provider_type == ProviderType::Tts && expected,
                "unexpected API key requirement for {}",
                descriptor.adapter
            );
        }
        assert_eq!(
            vela_server::database::secrets::adapter_supports_credential(descriptor.adapter),
            expected,
            "unexpected credential support for {}",
            descriptor.adapter
        );
        assert_eq!(
            vela_server::database::secrets::provider_secret_env("adapter_test", descriptor.adapter)
                .as_deref(),
            expected.then_some("VOICE_PROVIDER_ADAPTER_TEST_API_KEY"),
            "unexpected environment credential for {}",
            descriptor.adapter
        );
    }
}

#[test]
fn every_tts_adapter_registration_has_binding_rules() {
    let registry = compiled_provider_adapter_registry();
    for descriptor in registry.list(Some(ProviderType::Tts)) {
        assert!(
            registry.tts(descriptor.adapter).is_some(),
            "TTS adapter {} is missing binding rules",
            descriptor.adapter
        );
    }
}

#[test]
fn native_adapters_register_their_model_threads_and_physical_plan() {
    let expected = [
        (
            "silero_onnx",
            "silero_vad_v5",
            1,
            serde_json::json!({"model":"silero_vad_v5"}),
        ),
        (
            "zipformer_sherpa",
            "zipformer_vi_streaming",
            2,
            serde_json::json!({"model":"zipformer_vi_streaming"}),
        ),
        (
            "gipformer_sherpa_offline",
            "gipformer15_vi_int8",
            4,
            serde_json::json!({"model":"gipformer15_vi_int8"}),
        ),
        (
            "sensevoice_sherpa_offline",
            "sensevoice_small_int8",
            4,
            serde_json::json!({"model":"sensevoice_small_int8"}),
        ),
        (
            "zerotts_onnx",
            "zerotts_default",
            2,
            serde_json::json!({
                "model":"zerotts_default",
                "voice":"maichi",
                "language":"vi-VN",
                "delivery_mode":"stream"
            }),
        ),
        (
            "kokoro_vi_onnx",
            "kokoro_vi_contextbox",
            2,
            serde_json::json!({
                "model":"kokoro_vi_contextbox",
                "voice":"mai_linh",
                "language":"vi-VN"
            }),
        ),
        (
            "kokoro_vi_lite_onnx",
            "kokoro_vi_lite",
            2,
            serde_json::json!({
                "model":"kokoro_vi_lite",
                "voice":"diem_trinh",
                "language":"vi-VN"
            }),
        ),
        (
            "vifasttts_onnx",
            "vifasttts_ngochuyen_small",
            2,
            serde_json::json!({
                "model":"vifasttts_ngochuyen_small",
                "voice":"ngoc_huyen",
                "language":"vi-VN"
            }),
        ),
        (
            "bambu_onnx",
            "bambu_breeze_v1",
            4,
            serde_json::json!({
                "model":"bambu_breeze_v1",
                "voice":"vi_nu2_bac",
                "language":"vi-VN"
            }),
        ),
        (
            "vieneu",
            "vieneu_v3_turbo_fp32",
            2,
            serde_json::json!({
                "model":"vieneu_v3_turbo_fp32",
                "voice":"hai_dang",
                "language":"vi-VN"
            }),
        ),
    ];
    let registry = compiled_provider_adapter_registry();
    let mut runtime = RuntimeConfig::default();
    runtime.onnx.threads.clear();

    for (adapter, model_identity, default_threads, effective_config) in expected {
        let registration = registry
            .registration(adapter)
            .unwrap_or_else(|| panic!("{adapter} must have a registration"));
        let local = registry
            .local(adapter)
            .unwrap_or_else(|| panic!("{adapter} must register its local runtime"));
        assert_eq!(local.model_identity, model_identity, "{adapter}");
        assert_eq!(local.default_threads, default_threads, "{adapter}");
        assert_eq!(
            runtime.onnx.threads_for(adapter),
            default_threads,
            "deployment default threads for {adapter}"
        );
        assert!(
            !local.assets.revision().is_empty(),
            "{adapter} must declare a pinned model revision"
        );
        assert_eq!(
            local_model_identity(adapter),
            Some(model_identity),
            "{adapter}"
        );

        let descriptor = registration.descriptor;
        assert!(
            descriptor
                .capabilities
                .models
                .is_some_and(|models| models.iter().any(|model| model.id == model_identity)),
            "{adapter} must advertise its registered model identity"
        );
        let plan = local
            .planner
            .physical_plan(effective_config)
            .unwrap_or_else(|error| panic!("{adapter} rejected its effective config: {error}"));
        assert_eq!(plan.model_identity(), model_identity, "{adapter}");
    }

    for remote_adapter in ["openai", "chillaudio_ws", "edge_tts"] {
        assert!(
            registry.local(remote_adapter).is_none(),
            "remote adapter {remote_adapter} must not prepare local runtime assets"
        );
    }

    assert!(registry.registration("campplus_sherpa").is_none());
    assert_eq!(
        local_model_identity("campplus_sherpa"),
        Some("campplus_zh_en_advanced")
    );
    assert_eq!(runtime.onnx.threads_for("campplus_sherpa"), 1);
    assert_eq!(
        configured_physical_replicas("campplus_sherpa", serde_json::json!({}), &runtime),
        Some(1)
    );
}

#[test]
fn descriptors_expose_only_user_configuration_and_typed_decoding_choices() {
    let registry = compiled_provider_adapter_registry();
    for descriptor in registry.list(None) {
        let json = serde_json::to_value(descriptor).unwrap();
        let fields = json["config_schema"]["fields"].as_array().unwrap();
        assert!(fields.iter().all(|field| !matches!(
            field["key"].as_str(),
            Some("threads" | "num_threads" | "ws_url")
        )));
        if matches!(
            descriptor.adapter,
            "silero_onnx"
                | "zerotts_onnx"
                | "kokoro_vi_onnx"
                | "kokoro_vi_lite_onnx"
                | "vifasttts_onnx"
                | "bambu_onnx"
                | "zipformer_sherpa"
                | "gipformer_sherpa_offline"
                | "sensevoice_sherpa_offline"
        ) {
            assert!(fields.iter().all(|field| field["key"] != "model"));
        }
        if descriptor.adapter == "silero_onnx" {
            assert!(fields.is_empty());
        }
        if matches!(
            descriptor.adapter,
            "zipformer_sherpa" | "gipformer_sherpa_offline"
        ) {
            let decoding = fields
                .iter()
                .find(|field| field["key"] == "decoding_method")
                .unwrap();
            assert_eq!(decoding["type"], "select");
            assert_eq!(
                decoding["enum_values"],
                serde_json::json!(["greedy_search", "modified_beam_search"])
            );
        }
    }
    let chill = registry.get("chillaudio_ws").unwrap();
    assert_eq!(chill.capabilities.voices.unwrap().len(), 4);
    assert_eq!(chill.capabilities.languages.unwrap()[0].id, "vi");
    let edge = registry.get("edge_tts").unwrap();
    assert_eq!(edge.capabilities.languages.unwrap().len(), 142);
    assert_eq!(edge.capabilities.voices.unwrap().len(), 322);
    assert_eq!(edge.capabilities.languages.unwrap()[0].id, "vi-VN");
    assert_eq!(
        edge.capabilities.voices.unwrap()[0].id,
        "vi-VN-HoaiMyNeural"
    );
}

/// Every voice a local provider advertises is one it can actually load, because both come from the
/// same asset catalog.
#[test]
fn every_advertised_local_voice_is_an_installed_voice_asset() {
    for (adapter, voices) in [
        (
            "zerotts_onnx",
            vela_server::providers::tts::zerotts::assets::VOICES
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
        ),
        (
            "kokoro_vi_onnx",
            vela_server::providers::tts::kokoro_vi::assets::VOICES
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
        ),
        (
            "kokoro_vi_lite_onnx",
            vela_server::providers::tts::kokoro_vi_lite::assets::VOICES
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
        ),
        (
            "vifasttts_onnx",
            vela_server::providers::tts::vifasttts::assets::VOICES
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
        ),
        (
            "bambu_onnx",
            vela_server::providers::tts::bambu::assets::VOICES
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
        ),
    ] {
        let descriptor = compiled_provider_adapter_registry().get(adapter).unwrap();
        let advertised: HashSet<_> = descriptor
            .capabilities
            .voices
            .expect("local TTS advertises voices")
            .iter()
            .map(|voice| voice.id)
            .collect();
        assert_eq!(advertised, voices.iter().copied().collect(), "{adapter}");
    }
}

/// Adapters with local models own assets; remote and qualification adapters own none.
#[test]
fn asset_ownership_follows_whether_a_provider_loads_local_files() {
    for adapter in compiled_provider_adapter_registry()
        .list(None)
        .map(|descriptor| descriptor.adapter)
    {
        let owns_assets = compiled_provider_adapter_registry()
            .local(adapter)
            .is_some();
        assert_eq!(
            owns_assets,
            !matches!(
                adapter,
                "openai"
                    | "opencode_free"
                    | "llm_gateway"
                    | "chillaudio_ws"
                    | "chillaudio_task_tts"
                    | "chillaudio_task_asr"
                    | "edge_tts"
            ) && !adapter.starts_with("qualification_"),
            "{adapter}"
        );
    }
}

/// Each local adapter pins exactly one upstream revision, and it is what resource identity uses.
#[test]
fn every_local_adapter_pins_an_immutable_upstream_revision() {
    for adapter in [
        "silero_onnx",
        "zipformer_sherpa",
        "gipformer_sherpa_offline",
        "sensevoice_sherpa_offline",
        "zerotts_onnx",
        "kokoro_vi_onnx",
        "kokoro_vi_lite_onnx",
        "vifasttts_onnx",
        "bambu_onnx",
    ] {
        let revision = compiled_provider_adapter_registry()
            .local(adapter)
            .unwrap_or_else(|| panic!("{adapter} owns model files"))
            .assets
            .revision();
        assert!(!revision.is_empty(), "{adapter}");
        assert!(
            revision.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "{adapter} pins a content-addressed revision"
        );
    }
}

#[test]
#[ignore = "requires acknowledged installed ASR models; set PROVIDER_QUALIFICATION_CONFIG"]
fn native_transducers_accept_every_advertised_decoding_method() {
    use vela_server::{
        audio::PcmF32Mono,
        config::{AsrInstanceConfig, TransducerDecodingMethod},
    };
    let path = std::env::var("PROVIDER_QUALIFICATION_CONFIG").expect("qualification config");
    let (mut config, declared) =
        AppConfig::load_for_benchmark(&path, vela_server::config::BenchmarkTarget::AsrProvider)
            .expect("valid qualification configuration");
    // The model root is an internal constant relative to the working directory, so the gate runs
    // from the deployment directory that holds `models/`.
    let deployment_root = std::path::Path::new(&path).parent().unwrap();
    if config.runtime.onnx.library.is_relative() {
        config.runtime.onnx.library = deployment_root.join(&config.runtime.onnx.library);
    }
    std::env::set_current_dir(deployment_root).expect("enter the deployment directory");
    for adapter in ["zipformer_sherpa", "gipformer_sherpa_offline"] {
        let instance = declared
            .providers
            .asr
            .instances
            .values()
            .find(|instance| instance.adapter() == adapter)
            .expect("configured adapter");
        let factory = compiled_provider_adapter_registry()
            .asr_factory(adapter)
            .unwrap();
        for method in [
            TransducerDecodingMethod::GreedySearch,
            TransducerDecodingMethod::ModifiedBeamSearch,
        ] {
            let mut selected = instance.clone();
            match &mut selected {
                AsrInstanceConfig::ZipformerSherpa(options) => options.decoding_method = method,
                AsrInstanceConfig::GipformerSherpaOffline(options) => {
                    options.decoding_method = method
                }
                AsrInstanceConfig::SenseVoiceSherpaOffline(_)
                | AsrInstanceConfig::ChillAudioTaskAsr(_) => {
                    unreachable!("transducer ASR adapter")
                }
                #[cfg(feature = "qualification-providers")]
                AsrInstanceConfig::QualificationAsr(_) => unreachable!("native ASR adapter"),
            }
            let provider = factory
                .build(&selected, &config.runtime, 480_000)
                .expect("native recognizer accepts decoding mode");
            let mut session = provider.open().unwrap();
            session
                .push_pcm(&PcmF32Mono::new(vec![0.0; 16_000], 16_000))
                .unwrap();
            session.finish().unwrap();
        }
    }
}

#[test]
fn opencode_free_model_is_a_text_input_without_a_fixed_catalog() {
    let descriptor = compiled_provider_adapter_registry()
        .get("opencode_free")
        .unwrap();
    let wire = serde_json::to_value(descriptor).unwrap();
    let model = wire["config_schema"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["key"] == "model")
        .unwrap();
    assert_eq!(model["type"], "string");
    assert_eq!(model["required"], true);
    assert_eq!(model["max_length"], 256);
    assert!(model.get("enum_source").is_none());
    assert!(wire["capabilities"].get("models").is_none());
    assert_eq!(wire["discovery"]["models"], "unsupported");
}

#[test]
fn sensevoice_descriptor_and_desired_config_validation_cover_multilingual_options() {
    use vela_server::database::provider_config::validate_raw;

    let registry = compiled_provider_adapter_registry();
    let descriptor = registry.get("sensevoice_sherpa_offline").unwrap();
    assert_eq!(descriptor.provider_type, ProviderType::Asr);
    assert_eq!(descriptor.capabilities.streaming, Some(false));
    assert_eq!(descriptor.capabilities.offline, Some(true));
    assert_eq!(
        descriptor.capabilities.input_sample_rates,
        Some(&[16_000][..])
    );

    let languages: Vec<&str> = descriptor
        .capabilities
        .languages
        .unwrap()
        .iter()
        .map(|lang| lang.id)
        .collect();
    assert_eq!(languages, vec!["auto", "en", "zh", "ja", "ko", "yue"]);

    assert_eq!(
        validate_raw("sensevoice_sherpa_offline", "{}").unwrap(),
        r#"{"language":"auto","use_itn":true}"#
    );
    for lang in ["auto", "en", "zh", "ja", "ko", "yue"] {
        let raw = format!(r#"{{"language":"{lang}","use_itn":false}}"#);
        assert_eq!(
            validate_raw("sensevoice_sherpa_offline", &raw).unwrap(),
            raw
        );
    }
    assert!(validate_raw("sensevoice_sherpa_offline", r#"{"language":"fr"}"#).is_err());
    assert!(
        validate_raw(
            "sensevoice_sherpa_offline",
            r#"{"model":"sensevoice_small_int8"}"#
        )
        .is_err()
    );
    assert!(validate_raw("sensevoice_sherpa_offline", r#"{"num_threads":4}"#).is_err());
}

#[test]
fn every_registration_validates_valid_and_rejects_invalid_configuration() {
    use serde_json::{Value, json};
    use vela_server::database::provider_config::validate;

    let registry = compiled_provider_adapter_registry();
    let voice_for = |adapter: &str| {
        registry
            .get(adapter)
            .and_then(|descriptor| descriptor.capabilities.voices)
            .and_then(|voices| voices.first())
            .unwrap_or_else(|| panic!("{adapter} must publish its default voice"))
            .id
    };
    #[cfg_attr(not(feature = "qualification-providers"), allow(unused_mut))]
    let mut cases: Vec<(&str, Value, Value)> = vec![
        ("openai", json!({"model":"gpt-4o"}), json!({"model": 7})),
        (
            "opencode_free",
            json!({"model":"nemotron-3-ultra-free"}),
            json!({"model":"claude-opus-4-5"}),
        ),
        ("silero_onnx", json!({}), json!({"unknown":true})),
        ("zipformer_sherpa", json!({}), json!({"unknown":true})),
        (
            "gipformer_sherpa_offline",
            json!({}),
            json!({"language":"en"}),
        ),
        (
            "sensevoice_sherpa_offline",
            json!({}),
            json!({"language":"fr"}),
        ),
        (
            "zerotts_onnx",
            json!({"voice":voice_for("zerotts_onnx")}),
            json!({"unknown":true}),
        ),
        ("vieneu", json!({}), json!({"num_threads":4})),
        (
            "kokoro_vi_onnx",
            json!({"voice":voice_for("kokoro_vi_onnx")}),
            json!({"unknown":true}),
        ),
        (
            "kokoro_vi_lite_onnx",
            json!({"voice":voice_for("kokoro_vi_lite_onnx")}),
            json!({"unknown":true}),
        ),
        (
            "vifasttts_onnx",
            json!({"voice":voice_for("vifasttts_onnx")}),
            json!({"unknown":true}),
        ),
        (
            "bambu_onnx",
            json!({"voice":voice_for("bambu_onnx")}),
            json!({"unknown":true}),
        ),
        (
            "chillaudio_ws",
            json!({"voice":voice_for("chillaudio_ws")}),
            json!({"unknown":true}),
        ),
        ("edge_tts", json!({}), json!({"unknown":true})),
        (
            "chillaudio_task_tts",
            json!({"voice":"en_us_002"}),
            json!({"voice":"en_us_002","language":"vi-VN"}),
        ),
        (
            "chillaudio_task_asr",
            json!({}),
            json!({"language":"xx-XX"}),
        ),
    ];
    #[cfg(feature = "qualification-providers")]
    cases.extend([
        ("qualification_vad", json!({}), json!({"unknown":true})),
        ("qualification_asr", json!({}), json!({"unknown":true})),
        ("qualification_llm", json!({}), json!({"unknown":true})),
        ("qualification_tts", json!({}), json!({"unknown":true})),
    ]);

    let configured_adapters: HashSet<_> = cases.iter().map(|(adapter, _, _)| *adapter).collect();
    let registered_adapters: HashSet<_> = registry
        .list(None)
        .map(|descriptor| descriptor.adapter)
        .collect();
    assert_eq!(registered_adapters, configured_adapters);

    for (adapter, valid, invalid) in cases {
        let registration = registry
            .registration(adapter)
            .expect("compiled adapter has a registration");
        (registration.validate_config)(&valid)
            .unwrap_or_else(|_| panic!("{adapter} must validate its default configuration"));
        assert!(
            (registration.validate_config)(&invalid).is_err(),
            "{adapter} must reject invalid configuration"
        );
        validate(adapter, &valid)
            .unwrap_or_else(|_| panic!("{adapter} must validate through the public boundary"));
        assert!(
            validate(adapter, &invalid).is_err(),
            "{adapter} invalid configuration must be rejected through the public boundary"
        );
    }

    // Speaker adapters deliberately remain outside the shared provider registry.
    assert!(validate("campplus_sherpa", &json!({})).is_ok());
    assert!(validate("campplus_sherpa", &json!({"min_speech_ms":7_000})).is_err());
    #[cfg(feature = "qualification-providers")]
    {
        assert!(validate("qualification_speaker", &json!({})).is_ok());
        assert!(validate("qualification_speaker", &json!({"min_speech_ms":7_000})).is_err());
    }
}
