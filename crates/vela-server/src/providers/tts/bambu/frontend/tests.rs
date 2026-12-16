use std::collections::HashMap;

use super::{
    MAX_IDS, bounded, fold_foreign,
    ipa::{self, Phone},
    kokoro_map::KokoroMap,
    sentences::split_sentences,
    syllable::valid_syllable,
    words::{self, Lang, Phonemizer, Word},
};

/// text → reading; unknown text reads as itself.
struct FakeG2p(HashMap<&'static str, &'static str>);

impl Phonemizer for FakeG2p {
    fn phonemize(&self, text: &str) -> String {
        self.0
            .get(text)
            .map_or_else(|| text.to_owned(), |r| (*r).to_owned())
    }
}

fn word(text: &str, phonemes: &str, lang: Lang) -> Word {
    Word {
        text: text.into(),
        phonemes: phonemes.into(),
        lang,
    }
}

#[test]
fn syllable_validity_follows_vietnamese_spelling() {
    for valid in [
        "bay", "cá", "gì", "ke", "ghe", "nghiêng", "học", "quý", "sang",
    ] {
        assert!(valid_syllable(valid), "{valid}");
    }
    // A loanword, a stop coda without sắc/nặng, c- before a front vowel, gh- before a.
    for invalid in ["internet", "at", "ce", "gha", "quo", ""] {
        assert!(!valid_syllable(invalid), "{invalid}");
    }
}

#[test]
fn units_keep_marks_and_split_tones_and_stress() {
    assert_eq!(ipa::split_units("tʃaːw2"), ["tʃ", "aː", "w", "2"]);
    assert_eq!(ipa::split_units("ˈiɛn"), ["ˈ", "iɛ", "n"]);
    assert_eq!(ipa::split_units("t̪ə1n"), ["t̪", "ə1", "n"]);
}

#[test]
fn tones_cover_the_syllable_and_checked_syllables_get_their_own() {
    let phones = ipa::encode(&[
        word("xin", "sin", Lang::Vi),
        word(",", "", Lang::Punct),
        word("chào", "tʃaːw2", Lang::Vi),
        word("học", "hɔk6", Lang::Vi),
        word("cá", "kaːɜ", Lang::Vi),
    ]);
    let summary: Vec<(&str, u8)> = phones
        .iter()
        .map(|phone| (phone.symbol.as_str(), phone.tone))
        .collect();
    assert_eq!(
        summary,
        [
            ("s", 1),
            ("i", 1),
            ("n", 1),
            (",", 0),
            (" ", 0),
            ("tʃ", 2),
            ("aː", 2),
            ("w", 2),
            (" ", 0),
            ("h", 8),
            ("ɔ", 8),
            ("k", 8),
            (" ", 0),
            ("k", 3),
            ("aː", 3),
        ]
    );
}

#[test]
fn english_words_keep_stress_and_no_tone() {
    let phones = ipa::encode(&[word("email", "ˈiːmeɪl", Lang::En)]);
    let stressed: Vec<(&str, u8, u8)> = phones
        .iter()
        .map(|phone| (phone.symbol.as_str(), phone.stress, phone.tone))
        .collect();
    assert_eq!(
        stressed,
        [("iː", 1, 0), ("m", 0, 0), ("eɪ", 0, 0), ("l", 0, 0)]
    );
}

fn small_map() -> KokoroMap {
    let symbols: Vec<String> = [
        "<pad>", "<unk>", " ", ",", "s", "i", "n", "ɗ", "tʃ", "e-", "iː", "m",
    ]
    .map(String::from)
    .to_vec();
    let vocab: HashMap<String, i64> = [
        (" ", 16),
        (",", 3),
        ("s", 61),
        ("i", 51),
        ("n", 56),
        ("m", 55),
        ("ʧ", 133),
        ("ˈ", 156),
        ("ˌ", 157),
    ]
    .map(|(symbol, row)| (symbol.to_owned(), row))
    .into();
    KokoroMap::build(&symbols, &vocab).expect("small map")
}

fn phone(symbol: &str, tone: u8, stress: u8, lang: Lang, word: usize) -> Phone {
    Phone {
        symbol: symbol.into(),
        tone,
        stress,
        lang,
        word,
    }
}

#[test]
fn new_sounds_take_free_rows_and_tones_follow_the_last_vowel() {
    let map = small_map();
    // Free rows start at 1: ɗ is pinned to 79, e- takes 1, iː takes 2, tones 1..=8 take 4..=11.
    let ids = map.convert(&[
        phone("ɗ", 1, 0, Lang::Vi, 0),
        phone("i", 1, 0, Lang::Vi, 0),
        phone("n", 1, 0, Lang::Vi, 0),
        phone(" ", 0, 0, Lang::Punct, 0),
        phone("tʃ", 2, 0, Lang::Vi, 1),
        phone("e-", 2, 0, Lang::Vi, 1),
    ]);
    assert_eq!(ids, [79, 51, 4, 56, 16, 133, 1, 5]);
}

#[test]
fn english_stress_goes_before_the_vowel_and_unknown_symbols_are_skipped() {
    let map = small_map();
    let ids = map.convert(&[
        phone("iː", 0, 1, Lang::En, 0),
        phone("m", 0, 0, Lang::En, 0),
        phone("ʒ", 0, 0, Lang::En, 0),
    ]);
    assert_eq!(ids, [156, 2, 55]);
    assert!(!map.knows("ʒ"));
}

#[test]
fn ascii_syllables_read_as_english_are_promoted_unless_beside_english() {
    let g2p = FakeG2p(HashMap::from([
        ("sang", "sˈæŋ"),
        ("ở", "ə4"),
        ("ở sang", "ə4 saːŋ"),
        ("My", "mˈaɪ"),
        ("Left", "lˈɛft"),
        ("Foot", "fˈʊt"),
        ("đi", "ɗi"),
    ]));
    let promoted = words::analyze("đi sang", &g2p);
    assert_eq!(promoted[1], word("sang", "saːŋ", Lang::Vi));

    let guarded = words::analyze("My Left Foot", &g2p);
    assert!(
        guarded.iter().all(|word| word.lang == Lang::En),
        "{guarded:?}"
    );
}

#[test]
fn english_markup_is_dropped_and_keeps_its_words_english() {
    let g2p = FakeG2p(HashMap::from([("bin", "bˈɪn")]));
    let words = words::analyze("<en>bin</en>.", &g2p);
    assert_eq!(
        words,
        [word("bin", "bˈɪn", Lang::En), word(".", "", Lang::Punct)]
    );
}

#[test]
fn short_sentences_are_read_with_their_neighbour() {
    assert_eq!(
        split_sentences("Chào bạn. Hôm nay trời đẹp quá phải không? Ừ."),
        ["Chào bạn. Hôm nay trời đẹp quá phải không? Ừ."]
    );
    assert_eq!(
        split_sentences("TP. Hồ Chí Minh là thành phố lớn nhất nước"),
        ["TP. Hồ Chí Minh là thành phố lớn nhất nước."]
    );
}

#[test]
fn long_pieces_are_cut_at_a_comma_within_the_limit() {
    let clause = "một hai ba bốn năm sáu bảy tám chín mười";
    let text = vec![clause; 12].join(", ");
    let pieces = split_sentences(&text);
    assert!(pieces.len() > 1);
    assert!(pieces.iter().all(|piece| piece.chars().count() <= 400));
    assert!(pieces[0].ends_with(','));
}

#[test]
fn oversized_ids_split_at_a_word_space() {
    let space = 16;
    let mut ids = Vec::new();
    for _ in 0..200 {
        ids.extend([5, 6, space]);
    }
    let chunks = bounded(ids, space);
    assert_eq!(chunks.len(), 2);
    assert!(chunks.iter().all(|chunk| chunk.len() <= MAX_IDS - 2));
    assert!(chunks.iter().all(|chunk| chunk[0] != space));
}

#[test]
fn foreign_words_lose_their_diacritics_and_vietnamese_words_keep_theirs() {
    assert_eq!(
        fold_foreign("Chişinău, Søren và Hà Nội"),
        "Chisinau, Soren và Hà Nội"
    );
}

#[test]
#[ignore = "requires models/TTS/bambu local assets"]
fn reference_assets_map_every_symbol_and_tokenize_vietnamese() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models/TTS/bambu");
    let frontend = super::Frontend::open(
        &root.join("sea_g2p.bin"),
        &root.join("symbols_v3.json"),
        &root.join("kokoro_config.json"),
    )
    .expect("frontend");
    let chunks = frontend
        .token_chunks("Xin chào, hôm nay trời đẹp quá. Giá vàng tăng 1,5% trong phiên sáng nay.")
        .expect("chunks");
    assert_eq!(chunks.len(), 2);
    for chunk in &chunks {
        assert_eq!((chunk[0], chunk[chunk.len() - 1]), (0, 0));
        assert!(chunk.iter().all(|id| (0..178).contains(id)));
    }
}
