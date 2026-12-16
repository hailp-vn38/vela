//! Vietnamese pre-normalization rules, run before the SEA-G2P normalizer.
//!
//! Port of the model's reference `mirent_voice/text/vi_rules.py`: the model was trained on text
//! that went through these rules, so they are kept rule for rule and in the same order. They fix
//! the readings SEA-G2P gets wrong on its own (`1.500k`, `3x`, `Q3/2024`, `$15`, chemistry,
//! phone numbers, simple formulas).

mod general;
mod math;
mod set60;

use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

/// One substitution: a pattern and what replaces every match of it.
pub(super) struct Rule {
    pattern: Regex,
    replace: Replace,
}

enum Replace {
    /// A template: `${1}` names a group.
    Text(&'static str),
    With(fn(&Captures<'_>) -> String),
}

fn text(pattern: &str, replace: &'static str) -> Rule {
    Rule {
        pattern: Regex::new(pattern).expect("valid Bambu rule"),
        replace: Replace::Text(replace),
    }
}

fn with(pattern: &str, replace: fn(&Captures<'_>) -> String) -> Rule {
    Rule {
        pattern: Regex::new(pattern).expect("valid Bambu rule"),
        replace: Replace::With(replace),
    }
}

impl Rule {
    fn apply(&self, input: String) -> String {
        let replaced = match self.replace {
            Replace::Text(template) => self.pattern.try_replacen(&input, 0, template),
            Replace::With(function) => {
                self.pattern
                    .try_replacen(&input, 0, |captures: &Captures<'_>| function(captures))
            }
        };
        // A pattern that exceeds the backtracking limit leaves the text as it was.
        match replaced {
            Ok(std::borrow::Cow::Owned(output)) => output,
            _ => input,
        }
    }
}

/// Group `index` of a match, or "" when the group did not take part.
fn group<'t>(captures: &Captures<'t>, index: usize) -> &'t str {
    captures.get(index).map_or("", |found| found.as_str())
}

static BLANKS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[ \t]+").expect("valid blank regex"));

/// `pre_rules_vi`: the set60 fixes, then the math rules when the text looks like a formula, then
/// the general rules (without the everyday readings that clash with formulas).
pub(super) fn pre_rules_vi(input: &str) -> String {
    let mut output = input.to_owned();
    for rule in set60::RULES.iter() {
        output = rule.apply(output);
    }
    let in_math = math::is_math(&output);
    if in_math {
        for rule in math::RULES.iter() {
            output = rule.apply(output);
        }
    }
    for (index, rule) in general::RULES.iter().enumerate() {
        if in_math && general::SKIPPED_IN_MATH.contains(&index) {
            continue;
        }
        output = rule.apply(output);
    }
    BLANKS.replace_all(&output, " ").into_owned()
}

#[cfg(test)]
mod tests;
