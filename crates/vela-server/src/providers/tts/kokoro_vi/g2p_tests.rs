use super::fix_word;

#[test]
fn vietnamese_onsets_are_restored_after_the_generic_mapping() {
    assert_eq!(fix_word("tˈyə2ŋ", "Thường"), "θˈyə↘ŋ");
    assert_eq!(fix_word("tʃˈaː2w", "trào"), "ʈʂˈaː↘w");
    assert_eq!(fix_word("sˈaːw", "sao"), "ʂˈaːw");
    assert_eq!(fix_word("stˈɑp", "stop"), "stˈɑp");
    assert_eq!(fix_word("zˈɔ5", "gió"), "ʝˈɔʔ↗");
}

/// The port must reproduce the retired Python sidecar (`vig2p` over SEA-G2P) byte for byte.
#[test]
#[ignore = "requires models/TTS/kokoro_vi local assets"]
fn real_dictionary_matches_the_python_sidecar_fixture() {
    use std::path::PathBuf;

    #[derive(serde::Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }
    #[derive(serde::Deserialize)]
    struct Case {
        text: String,
        phonemes: String,
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fixture: Fixture = serde_json::from_slice(
        &std::fs::read(manifest.join("tests/fixtures/kokoro_vi_g2p_parity.json"))
            .expect("read parity fixture"),
    )
    .expect("parse parity fixture");
    let g2p = super::VietnameseG2p::load(&manifest.join("../../models/TTS/kokoro_vi/sea_g2p.bin"))
        .expect("open dictionary");

    assert!(!fixture.cases.is_empty());
    for case in fixture.cases {
        assert_eq!(
            g2p.phonemes(&case.text).unwrap(),
            case.phonemes,
            "{}",
            case.text
        );
    }
}
