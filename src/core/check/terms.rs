// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Words and phrases used to recognise legal claims and deadlines.

use super::{CCPA, GDPR, Word};

#[rustfmt::skip]
const LEGAL_SOURCES: [&str; 13] = [
    "act", "acts", "law", "laws", "legal", "legally", "legislation", "statute",
    "section", "sections", "regulation", "regulations", "apps",
];
/// These count as a legal source only before a number, because 'your app' is not 'APP 11'.
const CITING_WORDS: [&str; 3] = ["app", "s", "ss"];
#[rustfmt::skip]
const DUTY_WORDS: [&str; 14] = [
    "must", "shall", "required", "obliged", "obligated", "obligation", "obligations",
    "compelled", "duty", "duties", "entitled", "entitlement", "right", "rights",
];

/// Word patterns and why each needs rechecking.
pub(super) const PHRASES: [(&[&[&str]], &str); 2] = [
    (
        &[&["gdpr"], &["general", "data", "protection", "regulation"]],
        GDPR,
    ),
    (
        &[
            &["ccpa"],
            &["cpra"],
            &["california", "consumer", "privacy", "act"],
            &["california", "privacy", "rights", "act"],
        ],
        CCPA,
    ),
];

pub(super) const HTML_SIGNS: [&str; 2] = ["<!doctype", "<!--"];

pub(super) const NUMBER_WORDS: [&str; 27] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
];
pub(super) const QUALIFIERS: [&str; 4] = ["calendar", "business", "working", "clear"];
pub(super) const UNITS: [&str; 12] = [
    "hour",
    "hours",
    "day",
    "days",
    "week",
    "weeks",
    "fortnight",
    "fortnights",
    "month",
    "months",
    "year",
    "years",
];
/// A period after one of these says how long something lasted or how often it happens, not
/// when it is due.
pub(super) const NOT_A_DEADLINE: [&str; 8] = [
    "for", "last", "past", "previous", "once", "twice", "times", "every",
];

/// Whether the word at `index` of `sentence` is a legal source or a word of duty.
pub(super) fn is_source_or_duty(sentence: &[Word], index: usize) -> bool {
    let word = sentence[index].text.as_str();
    let next = sentence.get(index + 1).map_or("", |w| w.text.as_str());
    let number = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    LEGAL_SOURCES.contains(&word)
        || DUTY_WORDS.contains(&word)
        || (CITING_WORDS.contains(&word) && number(next))
        || is_short_section(word)
        || (["have", "has"].contains(&word) && next == "to")
}

/// A section cited as 's' and a number, such as 's41' or 's.20t'.
pub(super) fn is_short_section(word: &str) -> bool {
    word.starts_with('s')
        && word
            .trim_start_matches(['s', '.'])
            .starts_with(|c: char| c.is_ascii_digit())
}
