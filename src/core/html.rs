// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Page text normalisation for evidence hashes, as specified in `registry/README.md`, and
//! the fields a form page serves. It reads markup as text: it runs no script and fetches
//! nothing.

mod fields;

pub use fields::{
    Field, crude_runs, decode_any, field_names, fields, frames, has_file_input, read_fields,
};
pub(crate) use fields::{check_linked_prompts, scan_fields};

/// Elements whose content is never page text.
const SKIPPED: [&str; 6] = ["script", "style", "noscript", "template", "svg", "iframe"];
/// Skipped elements whose content is raw text, which ends at the first matching end tag.
const RAW_TEXT: [&str; 4] = ["script", "style", "noscript", "iframe"];
/// Escape text for safe insertion into HTML elements and attributes.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Whether a response is HTML: its media type names HTML in any letter case or, with no
/// `Content-Type`, its body starts like an HTML document.
pub fn is_html(content_type: Option<&str>, body: &[u8]) -> bool {
    match content_type {
        Some(media) => media.to_ascii_lowercase().contains("html"),
        None => {
            let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
            let start = body.trim_ascii_start();
            let head = start.get(..14).unwrap_or(start).to_ascii_lowercase();
            head.starts_with(b"<!doctype html") || head.starts_with(b"<html")
        }
    }
}

/// A start or end tag (or `<!` and `<?` markup) in the lowercased document.
struct Tag {
    start: usize,
    name: String,
    closing: bool,
    self_closing: bool,
    /// Index just past the tag's `>`, or the end of the document if it has none.
    end: usize,
    /// It has no `>`: it runs to the end of the document.
    unterminated: bool,
}

/// The tag starting at `from`, which holds `<`, or `None` if that `<` is text: markup
/// starts with a letter, `/` and a letter, `!` or `?`.
fn tag_at(lower: &str, from: usize) -> Option<Tag> {
    let bytes = lower.as_bytes();
    let closing = bytes.get(from + 1) == Some(&b'/');
    let start = from + 1 + usize::from(closing);
    let first = *bytes.get(start)?;
    if !(first.is_ascii_alphabetic() || !closing && (first == b'!' || first == b'?')) {
        return None;
    }
    let (end, unterminated) = tag_end(lower, from).map_or((lower.len(), true), |end| (end, false));
    let name = tag_name(&lower[start..end]).to_owned();
    Some(Tag {
        start: from,
        name,
        closing,
        self_closing: lower[..end].ends_with("/>"),
        end,
        unterminated,
    })
}

fn tag_name(text: &str) -> &str {
    text.split(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))
        .next()
        .unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq)]
enum Seen {
    No,
    Inside,
    Done,
}

/// The text of the first element called `name`, including any nested ones.
struct Region {
    name: &'static str,
    seen: Seen,
    depth: usize,
    text: String,
}

impl Region {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            seen: Seen::No,
            depth: 0,
            text: String::new(),
        }
    }

    fn tag(&mut self, tag: &Tag) {
        if tag.name != self.name {
            return;
        }
        match (self.seen, tag.closing) {
            (Seen::No, false) => (self.seen, self.depth) = (Seen::Inside, 1),
            (Seen::Inside, false) => self.depth += 1,
            (Seen::Inside, true) => {
                self.depth -= 1;
                if self.depth == 0 {
                    self.seen = Seen::Done;
                }
            }
            _ => {}
        }
    }

    fn push(&mut self, piece: &str) {
        if self.seen == Seen::Inside {
            self.text.push_str(piece);
        }
    }
}

/// The main text of an HTML page: the first `<main>` element, else `<body>`, else the
/// whole document, ignoring comments and skipped elements; tags removed; entities
/// decoded; whitespace collapsed to single spaces.
pub fn main_text(html: &str) -> String {
    page_text(html, false)
}

#[derive(Clone, Copy, PartialEq)]
enum Prompt {
    Label,
    Choices,
    Linked,
}

fn text_pieces(html: &str, prompt: Option<Prompt>, mut visit: impl FnMut(&str, Option<&Tag>)) {
    // ASCII lowercasing keeps every byte offset, so indexes into `lower` fit `html`.
    let lower = html.to_ascii_lowercase();
    let mut ignored = false; // The field scan reports any doubts about the markup.
    let mut i = 0;
    while i < html.len() {
        if lower[i..].starts_with("<!--") {
            i = after(&lower, i, "-->").unwrap_or(lower.len());
        } else if let Some(tag) = (lower.as_bytes()[i] == b'<')
            .then(|| tag_at(&lower, i))
            .flatten()
        {
            i = if matches!(prompt, Some(Prompt::Choices | Prompt::Linked))
                && !tag.closing
                && tag.name == "textarea"
            {
                // An apparent option or legend in a prefilled answer is just text.
                raw_text_end(&lower, tag.end, "textarea", Some(&mut ignored)).unwrap_or(lower.len())
            } else if tag.closing
                || !(SKIPPED.contains(&tag.name.as_str())
                    || prompt == Some(Prompt::Linked)
                        && matches!(tag.name.as_str(), "select" | "button" | "output"))
            {
                tag.end
            } else {
                skip_element(&lower, &tag, prompt.is_some().then_some(&mut ignored), None)
                    .unwrap_or(lower.len())
            };
            visit(" ", Some(&tag));
        } else {
            // A `<` that starts no markup is text.
            let from = i + usize::from(lower.as_bytes()[i] == b'<');
            let next = lower[from..].find('<').map_or(html.len(), |j| from + j);
            visit(&html[i..next], None);
            i = next;
        }
    }
}

/// Check words split by formatting within one prompt or option. A label ending
/// in "Pass" and an option starting with "word" are separate pieces of evidence.
pub(crate) fn check_prompts(html: &str, check: impl FnMut(&str)) {
    check_text(html, Prompt::Label, check);
}

/// A menu option or group legend can warn without naming any particular field.
pub(crate) fn check_choices(html: &str, check: impl FnMut(&str)) {
    check_text(html, Prompt::Choices, check);
}

fn check_text(html: &str, prompt: Prompt, mut check: impl FnMut(&str)) {
    let mut reading = prompt != Prompt::Choices;
    let mut legend = false;
    let mut words = String::new();
    let mut finish = |text: &mut String| {
        if !text.trim().is_empty() {
            check(&decode_any(text));
        }
        text.clear();
    };
    text_pieces(html, Some(prompt), |piece, tag| {
        if let Some(t) = tag {
            let name = t.name.as_str();
            if matches!(
                name,
                "input" | "textarea" | "select" | "option" | "optgroup" | "datalist" | "output"
            ) || prompt != Prompt::Label
                && matches!(name, "fieldset" | "legend" | "label" | "button")
            {
                finish(&mut words);
                if prompt == Prompt::Choices {
                    // Keep a legend's text on either side of a control separate.
                    // An input has no end tag. We already skipped the textarea's value.
                    if matches!(name, "fieldset" | "legend") {
                        legend = name == "legend" && !t.closing;
                    }
                    reading = match name {
                        "option" => !t.closing,
                        "optgroup" => false,
                        "input" | "textarea" | "legend" => legend,
                        _ => legend && t.closing,
                    };
                }
                return;
            }
        }
        if reading {
            words.push_str(piece);
        }
    });
    finish(&mut words);
}

fn page_text(html: &str, label: bool) -> String {
    let (mut main, mut body, mut all) = (Region::new("main"), Region::new("body"), String::new());
    text_pieces(html, label.then_some(Prompt::Label), |piece, tag| {
        if let Some(tag) = tag {
            main.tag(tag);
            body.tag(tag);
        }
        main.push(piece);
        body.push(piece);
        all.push_str(piece);
    });
    let text = if main.seen != Seen::No {
        main.text
    } else if body.seen != Seen::No {
        body.text
    } else {
        all
    };
    // In label text, legacy soft hyphens do not need a semicolon. Keep attribute
    // values and the register's evidence hash normalisation rules unchanged.
    let text = if label {
        text.replace("&shy;", "&#173;").replace("&shy", "&#173;")
    } else {
        text
    };
    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The value of attribute `wanted` (lowercase) in `tag`, the source of one start tag.
fn attribute(tag: &str, wanted: &str) -> Option<String> {
    attribute_range(tag, wanted).map(|r| tag[r].to_owned())
}

#[allow(clippy::too_many_lines)] // one scan over the tag, moved unchanged from xtask
pub(crate) fn attribute_range(tag: &str, wanted: &str) -> Option<std::ops::Range<usize>> {
    let bytes = tag.as_bytes();
    // Past `<` and the element name.
    let mut i = 1 + bytes[1..]
        .iter()
        .position(|&b| b.is_ascii_whitespace() || b == b'/' || b == b'>')
        .unwrap_or(bytes.len() - 1);
    loop {
        while bytes
            .get(i)
            .is_some_and(|&b| b.is_ascii_whitespace() || b == b'/')
        {
            i += 1;
        }
        let start = i;
        while bytes
            .get(i)
            .is_some_and(|&b| !b.is_ascii_whitespace() && !b"=/>".contains(&b))
        {
            i += 1;
        }
        if i == start {
            return None;
        }
        let key = tag[start..i].to_ascii_lowercase();
        while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        let value = if bytes.get(i) == Some(&b'=') {
            i += 1;
            while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
                i += 1;
            }
            let (from, to) = match bytes.get(i) {
                Some(&quote @ (b'"' | b'\'')) => {
                    let end = bytes[i + 1..]
                        .iter()
                        .position(|&b| b == quote)
                        .map_or(bytes.len(), |k| i + 1 + k);
                    (i + 1, end)
                }
                _ => {
                    let end = bytes[i..]
                        .iter()
                        .position(|&b| b.is_ascii_whitespace() || b == b'>')
                        .map_or(bytes.len(), |k| i + k);
                    (i, end)
                }
            };
            i = (to + 1).min(bytes.len());
            from..to
        } else {
            i..i
        };
        if key == wanted {
            return Some(value);
        }
    }
}

/// The index just past the end of the skipped element that `start` opens, or `None` if the
/// document ends first. Raw-text elements end at their first end tag; `template` and `svg`
/// nest, skipping comments and CDATA sections, and `<svg/>` closes itself.
fn skip_element(
    lower: &str,
    start: &Tag,
    mut saved_form: Option<&mut bool>,
    lists: Option<&fields::Labels>,
) -> Option<usize> {
    let name = start.name.as_str();
    if RAW_TEXT.contains(&name) {
        return raw_text_end(lower, start.end, name, saved_form);
    }
    if name == "svg" && start.self_closing {
        return Some(start.end);
    }
    let mut depth = 1;
    let mut i = start.end;
    while let Some(j) = lower[i..].find('<').map(|j| i + j) {
        if lower[j..].starts_with("<!--") {
            i = after(lower, j, "-->")?;
            continue;
        }
        if lower[j..].starts_with("<![cdata[") {
            i = after(lower, j, "]]>")?;
            continue;
        }
        let Some(tag) = tag_at(lower, j) else {
            i = j + 1;
            continue;
        };
        i = tag.end;
        if name == "option"
            && let Some(lists) = lists
            && lists.ends_option(&tag, saved_form.as_deref_mut())
        {
            // An `option` may omit its end tag: the next option or the list's end closes it.
            return Some(if tag.closing && tag.name == "option" {
                i
            } else {
                j
            });
        }
        if !tag.closing
            && (RAW_TEXT.contains(&tag.name.as_str())
                || saved_form.is_some() && tag.name == "textarea")
        {
            i = raw_text_end(lower, i, &tag.name, saved_form.as_deref_mut())?;
        } else if tag.name == name {
            if tag.closing {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            } else if !(name == "svg" && tag.self_closing) {
                depth += 1;
            }
        }
    }
    None
}

/// The index just past the first `</name>` end tag at or after `from`, or `None` if the
/// document ends first. `</scripture>` does not end a `script`.
fn raw_text_end(
    lower: &str,
    from: usize,
    name: &str,
    saved_form: Option<&mut bool>,
) -> Option<usize> {
    let close = format!("</{name}");
    let mut i = from;
    while let Some(j) = lower[i..].find(&close).map(|j| i + j + close.len()) {
        let boundary = lower.as_bytes().get(j);
        if boundary.is_none_or(|&b| b.is_ascii_whitespace() || b == b'/' || b == b'>') {
            let at = j - close.len();
            if let Some(unsure) = saved_form {
                // An extra quote can make the weekly reader skip the next field.
                // For saved forms, compare only as far as the actual end tag.
                let end = fields::html_tag_end(lower, at)?;
                *unsure |= tag_end(&lower[..end], at) != Some(end);
                return Some(end);
            }
            return tag_end(lower, at);
        }
        i = j;
    }
    None
}

/// The index just past the `>` that ends the tag starting at `from`, skipping quoted
/// attribute values, or `None` if the document ends first.
fn tag_end(lower: &str, from: usize) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut i = from + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'>' => return Some(i + 1),
            b'=' => {
                i += 1;
                while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
                    i += 1;
                }
                if let Some(&quote @ (b'"' | b'\'')) = bytes.get(i) {
                    i = bytes[i + 1..]
                        .iter()
                        .position(|&b| b == quote)
                        .map_or(bytes.len(), |j| i + 1 + j + 1);
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// The index just past the next `needle` at or after `from`, or `None` if there is none.
fn after(lower: &str, from: usize, needle: &str) -> Option<usize> {
    lower[from..].find(needle).map(|j| from + j + needle.len())
}

/// `end`, or the end of the document if nothing ended the element there, which `unsure`
/// then notes.
fn or_end(end: Option<usize>, lower: &str, unsure: &mut bool) -> usize {
    *unsure |= end.is_none();
    end.unwrap_or(lower.len())
}

/// The index just past the comment starting at `from`, noting in `unsure` one a browser may
/// end elsewhere: with no `-->`, or holding `--!>`, which a browser also ends a comment with.
fn comment_end(lower: &str, from: usize, unsure: &mut bool) -> usize {
    let end = or_end(after(lower, from, "-->"), lower, unsure);
    *unsure |= lower[from..end].contains("--!>");
    end
}

/// Email addresses hidden by Cloudflare's email obfuscation, which replaces each address in
/// a page with `data-cfemail="<hex>"` or a `/cdn-cgi/l/email-protection#<hex>` link. The
/// first byte of the hex is a key XORed with each following byte. Cloudflare writes both
/// forms in double-quoted attributes, so the hex must end at a double quote; any other
/// character there makes the payload malformed.
pub fn cloudflare_emails(html: &str) -> Vec<String> {
    let mut emails = Vec::new();
    for marker in ["data-cfemail=\"", "/cdn-cgi/l/email-protection#"] {
        for (i, _) in html.match_indices(marker) {
            let rest = &html[i + marker.len()..];
            let end = rest
                .find(|c: char| !c.is_ascii_hexdigit())
                .unwrap_or(rest.len());
            if rest[end..].starts_with('"') {
                emails.extend(decode_cloudflare(&rest[..end]));
            }
        }
    }
    emails
}

fn decode_cloudflare(hex: &str) -> Option<String> {
    if hex.len() < 4 || !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .ok()?;
    let (key, rest) = bytes.split_first()?;
    String::from_utf8(rest.iter().map(|b| b ^ key).collect()).ok()
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        // An entity is at most 10 bytes before its `;`, so look no further.
        let decoded = rest
            .bytes()
            .take(11)
            .position(|b| b == b';')
            .and_then(|semi| entity(&rest[1..semi]).map(|c| (c, semi + 1)));
        match decoded {
            Some((c, len)) => {
                out.push(c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn entity(name: &str) -> Option<char> {
    let numeric = |digits: &str, radix| {
        u32::from_str_radix(digits, radix)
            .ok()
            .and_then(char::from_u32)
    };
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            Some(hex) => numeric(hex, 16),
            None => name.strip_prefix('#').and_then(|dec| numeric(dec, 10)),
        },
    }
}

#[cfg(test)]
mod tests;
