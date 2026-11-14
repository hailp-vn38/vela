use std::collections::HashMap;

use sea_g2p_rs::lang::vi::Normalizer;

use super::{CHUNK_PHONEME_BUDGET, Lexicon, adapt, compound_parts, normalize, phoneme_chunks};

/// word → (reading, English reading for words both languages claim).
struct FakeLexicon(HashMap<&'static str, (&'static str, Option<&'static str>)>);

impl Lexicon for FakeLexicon {
    fn lookup(&self, word: &str, prefer_english: bool) -> Option<String> {
        let (reading, english) = self.0.get(word.to_lowercase().as_str())?;
        Some(
            match (prefer_english, english) {
                (true, Some(english)) => english,
                _ => reading,
            }
            .to_string(),
        )
    }
}

fn lexicon() -> FakeLexicon {
    FakeLexicon(HashMap::from([
        ("xin", ("sin1", None)),
        ("chào", ("tʃaːw2", None)),
        ("thầy", ("təj2", None)),
        ("trời", ("tʃəːj2", None)),
        ("giờ", ("zəː2", None)),
        ("sáng", ("saːŋ3", None)),
        ("hello", ("<en>həlˈoʊ", None)),
        ("deep", ("<en>dˈiːp", None)),
        ("seek", ("<en>sˈiːk", None)),
        ("open", ("<en>ˈoʊpən", None)),
        ("router", ("<en>ɹˈuːtɚ", None)),
        ("ai", ("aːj1", Some("<en>ˌeɪˈaɪ"))),
        ("ide", ("<en>ˈaɪd", None)),
    ]))
}

#[test]
fn vietnamese_readings_are_rewritten_into_the_kokoro_vocabulary() {
    assert_eq!(phoneme_chunks("Xin chào.", &lexicon()), vec!["sin→ ʧaːw↘"]);
    // SEA-G2P merges these onsets; the written word restores the distinction.
    assert_eq!(adapt("təj2", "thầy"), "θəj↘");
    assert_eq!(adapt("tʃəːj2", "trời"), "ʈʂəːj↘");
    assert_eq!(adapt("zəː2", "giờ"), "ʝəː↘");
    assert_eq!(adapt("saːŋ3", "sáng"), "ʂaːŋ↗");
    assert_eq!(adapt("<en>dʒˈʌmp", "jump"), "ʤˈʌmp");
}

#[test]
fn english_acronyms_and_unknown_words_each_take_their_own_route() {
    let lexicon = lexicon();
    assert_eq!(phoneme_chunks("hello", &lexicon), vec!["həlˈoʊ"]);
    // A short all-caps token prefers the English side of a shared word.
    assert_eq!(phoneme_chunks("AI", &lexicon), vec!["ˌeɪˈaɪ"]);
    // No English reading: spelled letter by letter.
    assert_eq!(phoneme_chunks("VN", &lexicon), vec!["viː ɛn"]);
    // Listed acronyms are spelled even though the dictionary has a word reading.
    assert_eq!(phoneme_chunks("IDE", &lexicon), vec!["aɪ diː iː"]);
    // Authored pronunciation wins over the dictionary.
    assert_eq!(phoneme_chunks("Groq", &lexicon), vec!["ɡɹˈɑːk"]);
    // Explicit and implicit compounds are read part by part.
    assert_eq!(phoneme_chunks("DeepSeek", &lexicon), vec!["dˈiːp sˈiːk"]);
    assert_eq!(
        phoneme_chunks("openrouter", &lexicon),
        vec!["ˈoʊpən ɹˈuːtɚ"]
    );
    // Out of dictionary: spelled.
    assert_eq!(phoneme_chunks("xyz", &lexicon), vec!["ɛks waɪ ziː"]);
}

#[test]
fn compound_boundaries_follow_hyphens_and_capital_runs() {
    assert_eq!(compound_parts("DeepSeek"), ["Deep", "Seek"]);
    assert_eq!(compound_parts("GPTModel"), ["GPT", "Model"]);
    assert_eq!(compound_parts("fine-tuning"), ["fine", "tuning"]);
    assert_eq!(compound_parts("hello"), ["hello"]);
}

#[test]
fn symbols_are_left_out_and_unsayable_text_becomes_a_pause() {
    let lexicon = lexicon();
    assert_eq!(phoneme_chunks("xin → chào", &lexicon), vec!["sin→ ʧaːw↘"]);
    // A final full stop is not voiced; a question mark still shapes intonation.
    assert_eq!(phoneme_chunks("xin chào…", &lexicon), vec!["sin→ ʧaːw↘"]);
    assert_eq!(phoneme_chunks("xin chào?", &lexicon), vec!["sin→ ʧaːw↘ ?"]);
    assert_eq!(phoneme_chunks("→ 日本", &lexicon), vec!["."]);
}

#[test]
fn long_text_splits_at_the_last_sentence_end_within_the_budget() {
    let lexicon = lexicon();
    let sentence = "xin chào chào chào chào chào chào chào chào chào.";
    let text = [sentence; 12].join(" ");
    let chunks = phoneme_chunks(&text, &lexicon);

    assert!(chunks.len() > 1);
    assert!(
        chunks
            .iter()
            .all(|chunk| chunk.chars().count() <= CHUNK_PHONEME_BUDGET)
    );
    // Every chunk is whole sentences: rejoining with the dropped full stops restores the text.
    assert_eq!(
        chunks.join(" . "),
        vec![phoneme_chunks(sentence, &lexicon).join(" "); 12].join(" . ")
    );
}

#[test]
fn normalization_expands_numbers_but_keeps_written_names_for_the_word_router() {
    let normalizer = Normalizer::new("vi", None);
    let normalized = normalize(&normalizer, "Tôi dùng ChatGPT và GPU lúc 14:30, nóng 37°C");

    // Without protection the normalizer spells these itself, in lowercase.
    assert!(normalized.contains("ChatGPT"), "{normalized}");
    assert!(normalized.contains("GPU"), "{normalized}");
    assert!(!normalized.trim_end().ends_with('.'), "{normalized}");
    assert!(
        normalized.contains("mười bốn giờ ba mươi phút"),
        "{normalized}"
    );
    assert!(normalized.contains("ba mươi bảy độ xê"), "{normalized}");
    assert!(!normalized.contains('<'), "{normalized}");
}

/// The port must agree with the model card's reference frontend on its own normalized text.
/// Regenerate the fixture by running `frontend/frontend.ts` `phonemizeChunks` over the same texts.
#[test]
#[ignore = "requires models/TTS/kokoro_vi_lite local assets"]
fn real_dictionary_matches_the_reference_frontend_fixture() {
    use std::path::PathBuf;

    use sea_g2p_rs::core::dict::PhonemeDict;

    use super::SeaLexicon;
    use crate::providers::tts::kokoro_common::Tokenizer;

    #[derive(serde::Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }
    #[derive(serde::Deserialize)]
    struct Case {
        normalized: String,
        phonemes: Vec<String>,
        tokens: Vec<Vec<i64>>,
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../../models/TTS/kokoro_vi_lite");
    let fixture: Fixture = serde_json::from_slice(
        &std::fs::read(manifest.join("tests/fixtures/kokoro_vi_lite_frontend_parity.json"))
            .expect("read parity fixture"),
    )
    .expect("parse parity fixture");
    let lexicon = SeaLexicon(
        PhonemeDict::new(root.join("sea_g2p.bin").to_str().unwrap()).expect("open dictionary"),
    );
    let tokenizer = Tokenizer::load(&root.join("config.json")).expect("load vocabulary");

    assert!(!fixture.cases.is_empty());
    for case in fixture.cases {
        // The reference keeps a final full stop; this frontend drops it (and its two tokens).
        let expected: Vec<(&str, &[i64])> = case
            .phonemes
            .iter()
            .zip(&case.tokens)
            .map(|(phonemes, tokens)| match phonemes.strip_suffix(" .") {
                Some(stripped) => (stripped, &tokens[..tokens.len() - 3]),
                None => (phonemes.as_str(), &tokens[..tokens.len() - 1]),
            })
            .collect();
        let phonemes = phoneme_chunks(&case.normalized, &lexicon);
        assert_eq!(
            phonemes,
            expected.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
            "{}",
            case.normalized
        );
        let tokens: Vec<Vec<i64>> = phonemes
            .iter()
            .map(|chunk| {
                let mut ids = vec![0];
                ids.extend(tokenizer.encode(chunk).expect("encode chunk"));
                ids.push(0);
                ids
            })
            .collect();
        let expected_tokens: Vec<Vec<i64>> = expected
            .iter()
            .map(|(_, tokens)| [*tokens, &[0]].concat())
            .collect();
        assert_eq!(tokens, expected_tokens, "{}", case.normalized);
    }
}
