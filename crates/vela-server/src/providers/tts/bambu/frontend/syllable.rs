//! Vietnamese syllable validity (onset + rime + tone, as written): port of the reference
//! `vi_syllable.py`. It decides whether a diacritic-less word can be read as Vietnamese.

use std::{collections::HashSet, sync::LazyLock};

use unicode_normalization::UnicodeNormalization;

const ONSETS: &[&str] = &[
    "ngh", "ng", "nh", "ch", "tr", "th", "ph", "kh", "gh", "gi", "qu", "b", "c", "d", "đ", "g",
    "h", "k", "l", "m", "n", "p", "q", "r", "s", "t", "v", "x",
];

static RIMES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "a ai ao au ay am an ang anh ap at ac ach \
     ă ăm ăn ăng ăp ăt ăc  â âu ây âm ân âng âp ât âc \
     e eo em en eng ep et ec  ê êu êm ên ênh êp êt êch \
     i iu im in inh ip it ich ia iêu iêm iên iêng iêp iêt iêc \
     y yêu yêm yên yêng yêt \
     o oi om on ong op ot oc oa oai oao oay oam oan oang oanh oap oat oac oach oe oen oet oeo oă oăm oăn oăng oăc oăt oong ooc \
     ô ôi ôm ôn ông ôp ôt ôc  ơ ơi ơm ơn ơp ơt \
     u ui um un ung up ut uc ua uai uay uây uân uât uê uên uênh uêch uy uya uyên uyêt uynh uych uyt uyu uơ uô uôi uôm uôn uông uôc uôt \
     ư ưa ưi ưu ưng ưc ưt ưm ươ ươi ươm ươn ương ươp ươc ươt ươu"
        .split_whitespace()
        .collect()
});

/// The base letters and the tone (`s` sắc, `j` nặng, …) of one lower-case token.
fn split_tone(token: &str) -> (String, Option<char>) {
    let mut tone = None;
    let mut base = String::new();
    for c in token.nfd() {
        match c {
            '\u{300}' => tone = Some('f'),
            '\u{301}' => tone = Some('s'),
            '\u{309}' => tone = Some('r'),
            '\u{303}' => tone = Some('x'),
            '\u{323}' => tone = Some('j'),
            _ => base.push(c),
        }
    }
    (base.nfc().collect(), tone)
}

/// True if `token` (lower case, NFC) is a valid onset + rime + tone combination of Vietnamese.
pub(super) fn valid_syllable(token: &str) -> bool {
    let (base, tone) = split_tone(token);
    let onset = ONSETS
        .iter()
        .copied()
        .find(|onset| base.starts_with(onset))
        .unwrap_or("");
    let rime = &base[onset.len()..];
    let mut candidates = vec![(onset.to_owned(), rime.to_owned())];
    if onset == "gi" {
        // gì, gìn: onset g + rime i…
        candidates.push(("g".to_owned(), format!("i{rime}")));
    }
    candidates.iter().any(|(on, rime)| {
        let Some(next) = rime.chars().next() else {
            return false;
        };
        if !RIMES.contains(rime.as_str()) {
            return false;
        }
        let front = "eêiy".contains(next) || rime.starts_with("iê") || rime.starts_with("yê");
        if matches!(on.as_str(), "k" | "gh" | "ngh")
            && !("eêi".contains(next) || rime.starts_with("iê"))
        {
            return false;
        }
        if matches!(on.as_str(), "c" | "g" | "ng") && front && !(on == "g" && onset == "gi") {
            return false;
        }
        if on == "qu" && "uo".contains(next) {
            return false;
        }
        let stop_coda =
            (["c", "p", "t"].iter().any(|coda| rime.ends_with(coda))) || rime.ends_with("ch");
        !(stop_coda && !matches!(tone, Some('s' | 'j')))
    })
}
