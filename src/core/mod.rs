// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Pure logic over values: no files, network or terminal.

use sha2::{Digest, Sha256};

pub mod audit;
pub mod check;
pub mod checklist;
pub mod deadline;
pub mod demo;
pub mod embedded;
pub mod form;
pub mod html;
pub mod law;
pub mod letters;
pub mod mbox;
pub mod plan;
pub mod profile;
pub mod register;
pub mod tracker;

/// The SHA-256 of `bytes` in lowercase hex.
pub fn sha256(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    out
}

/// Characters of a field's name or label `registry check-form` shows.
pub(crate) const MAX_LABEL: usize = 60;

/// The name the state file gives `value`, such as `refused-with-reasons`.
pub(crate) fn named(value: impl serde::Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .expect("a unit variant serialises as its name")
}

// Unicode 17 Default_Ignorable_Code_Point, except variation selectors, plus
// controls, line separators and the blank braille pattern.
pub(crate) fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fff8}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e00ff}'
                | '\u{e01f0}'..='\u{e0fff}'
        )
}

/// Escape control, BiDi, line-separator and default-ignorable characters.
/// When `field` is true, also escape private-use characters, collapse whitespace
/// and cap output at [`MAX_LABEL`] characters.
pub(crate) fn printable(text: &str, field: bool) -> String {
    let mut shown = String::new();
    let mut space = false;
    let mut left = if field { MAX_LABEL } else { usize::MAX };
    for c in text.chars() {
        if left == 0 {
            break;
        }
        // A saved form can rely on a private font that the terminal lacks.
        let private = matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{ffffd}' | '\u{100000}'..='\u{10fffd}');
        let escaped = hidden(c) || field && private;
        if escaped {
            let escape = c.escape_unicode();
            if escape.len() > left {
                shown.push('…');
                break;
            }
            left -= escape.len();
            shown.extend(escape);
        } else {
            if field && space && c.is_whitespace() {
                continue;
            }
            shown.push(if field && c.is_whitespace() { ' ' } else { c });
            left -= 1;
        }
        space = !escaped && c.is_whitespace();
    }
    shown
}
