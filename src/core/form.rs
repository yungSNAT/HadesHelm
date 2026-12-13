// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! What a saved form page would ask of the user: its fields, which ask for personal
//! details, and signs of a password, identity document or file upload. The rules are word
//! patterns over each field's name, `id`, `autocomplete` and label, so they can miss a field
//! or misname one; a form drawn by a script shows no fields at all. Neither answer is 'none
//! found' unless a crude second scan of the raw page agrees and the reader met nothing it
//! does not fully handle.

use std::borrow::Cow;
use std::collections::HashSet;

use serde::Serialize;

use crate::core::html::{self, Field};

/// A personal detail a form field asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Personal {
    Name,
    Address,
    DateOfBirth,
    IdentityDocument,
    Phone,
    Email,
}

/// One field and the personal detail it asks for, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub field: Field,
    pub personal: Option<Personal>,
}

/// Whether a saved page shows that its form asks for something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    /// The reader found none, but the crude scan found a sign of one or the reader met
    /// markup it does not fully handle: the person should read the page.
    Unclear,
    /// Neither scan found one: not that the form asks for none.
    NoneFound,
}

/// What a form page asks of the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormPage {
    pub fields: Vec<Asked>,
    /// A password field, which may mean the user needs an account.
    pub account: Answer,
    /// A file upload anywhere in the page, shown or not, or a field naming an identity
    /// document.
    pub identity_document: Answer,
    /// How many `iframe` and `frame` tags the page holds: a form inside one is not read.
    pub frames: usize,
}

impl FormPage {
    /// The personal details the fields ask for, each once.
    pub fn personal(&self) -> Vec<Personal> {
        let mut found: Vec<Personal> = self.fields.iter().filter_map(|a| a.personal).collect();
        found.sort_unstable();
        found.dedup();
        found
    }
}

fn asked_fields(page: &str, mut check: impl FnMut(&str)) -> (Vec<Asked>, bool, Cow<'_, str>) {
    // A separate 'Terms apply' label must not turn 'Licence' into a consent prompt.
    let mut documents = HashSet::new();
    let mut controls = Vec::new();
    let (fields, unsure) = html::scan_fields(
        page,
        false,
        |i, label| {
            if names_document(label) {
                documents.insert(i);
            }
        },
        |tag| controls.push(tag),
        |source| html::check_prompts(source, &mut check),
    );
    let unclear_link = html::check_linked_prompts(page, &controls, check);
    let mut raw = Cow::Borrowed(page);
    let fields: Vec<Asked> = fields
        .into_iter()
        .enumerate()
        .map(|(i, field)| {
            let consent = licence_consent(&field);
            if consent {
                // Discount only this checkbox's bare identifiers in the second scan. Keep
                // other prompts, including hidden controls with the same name.
                let tag = controls[i].clone();
                for (key, value) in [("name", &field.name), ("id", &field.id)] {
                    if bare_licence(value)
                        && let Some(r) = html::attribute_range(&page[tag.clone()], key)
                    {
                        let start = tag.start + r.start;
                        raw.to_mut()
                            .replace_range(start..start + r.len(), &"x".repeat(r.len()));
                    }
                }
            }
            Asked {
                personal: personal(&field, documents.contains(&i), consent),
                field,
            }
        })
        .collect();
    (fields, unsure || unclear_link, raw)
}

fn bare_licence(value: &str) -> bool {
    value.eq_ignore_ascii_case("licence") || value.eq_ignore_ascii_case("license")
}

fn licence_consent(field: &Field) -> bool {
    if field.kind != "checkbox" || !(bare_licence(&field.name) || bare_licence(&field.id)) {
        return false;
    }
    let words = field_words(&field.label);
    (0..words.len()).any(|i| licence_terms(&words[i..]))
}

fn licence_terms(words: &[String]) -> bool {
    let after = 1 + usize::from(words.get(1).is_some_and(|w| w == "s"));
    matches!(words[0].as_str(), "licence" | "license")
        && words
            .get(after)
            .is_some_and(|w| matches!(w.as_str(), "agreement" | "terms"))
}

/// Read the fields of a saved form page.
pub fn read(page: &str) -> FormPage {
    let (upload, unsure_upload) = html::has_file_input(page);
    // A frame's `srcdoc` holds a page of its own, which neither scan reads.
    let (frames, srcdoc) = html::frames(page);
    // The crude scan: signs in the tags and labels as written, hidden, commented or not.
    let (mut crude_upload, mut crude_password, mut crude_document) = (false, false, false);
    let mut check = |text: &str| {
        let squashed: String = text
            .to_lowercase()
            .chars()
            .filter(|&c| c.is_alphanumeric() || c == '=')
            .collect();
        crude_upload |= squashed.contains("type=file");
        crude_password |= squashed.contains("password");
        crude_document |= names_document(text);
    };
    // Check words across formatting, including in labels suppressed by a fallback
    // menu. A comment or quoted attribute can contain `</label>` before the real end.
    let (fields, unsure, raw) = asked_fields(page, &mut check);
    html::check_choices(&raw, &mut check);
    for run in html::crude_runs(&raw) {
        check(&run);
        // The field reader skips hidden and commented labels. Their markup can
        // still split a warning across tags.
        if run
            .get(..6)
            .is_some_and(|s| s.eq_ignore_ascii_case("<label"))
        {
            html::check_prompts(&run, &mut check);
        }
    }
    let answer = |found: bool, sign: bool| {
        if found {
            Answer::Yes
        } else if sign || unsure || unsure_upload || srcdoc {
            Answer::Unclear
        } else {
            Answer::NoneFound
        }
    };
    FormPage {
        account: answer(
            fields.iter().any(|a| a.field.kind == "password"),
            crude_password,
        ),
        identity_document: answer(
            upload
                || fields
                    .iter()
                    .any(|a| a.personal == Some(Personal::IdentityDocument)),
            crude_upload || crude_document,
        ),
        fields,
        frames,
    }
}

/// Words that name an identity document as whole words, with any spaces or punctuation
/// between their own words or none ('Tax file  number', `tax_file_number`, 'IDCard'), but
/// never inside a longer word: 'Bus pass portal' holds no passport, 'paid card' no ID card,
/// and a 'customer ID' is no identity document.
const DOCUMENTS: [&str; 19] = [
    "photo id",
    "proof of id",
    "id card",
    "id document",
    "tfn",
    "licence",
    "license",
    "passport",
    "medicare",
    "identity document",
    "proof of identity",
    "proof of your identity",
    "verify your identity",
    "identification",
    "birth certificate",
    "proof of age",
    "immicard",
    "utility bill",
    "tax file number",
];

/// Words split at anything not a letter or digit,
/// where a lower-case letter meets a capital and where letters meet digits.
fn field_words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in text.chars() {
        let joined = last.is_alphanumeric()
            && !(last.is_lowercase() && c.is_uppercase())
            && last.is_numeric() == c.is_numeric();
        match words.last_mut() {
            _ if !c.is_alphanumeric() => {}
            Some(word) if joined => word.extend(c.to_lowercase()),
            _ => words.push(c.to_lowercase().collect()),
        }
        last = c;
    }
    words
}

/// Look for a name in [`DOCUMENTS`], its plural or a field name like `passportnumber`.
fn names_document(text: &str) -> bool {
    let words = field_words(text);
    DOCUMENTS.iter().any(|name| {
        let name = name.replace(' ', "");
        (0..words.len()).any(|i| {
            let mut spelt = String::new();
            // A licence agreement, or the licence's terms, asks for consent.
            if matches!(name.as_str(), "licence" | "license") && licence_terms(&words[i..]) {
                return false;
            }
            words[i..].iter().any(|word| {
                spelt.push_str(word);
                spelt.len() >= name.len()
            }) && matches!(
                spelt.strip_prefix(&name),
                Some("" | "s" | "number" | "no" | "id" | "card")
            )
        })
    })
}

/// The personal detail `field` asks for, by its type and words. The order matters: an
/// 'email address' is an email, not an address, and a 'business name' is no one's name.
fn personal(field: &Field, document_label: bool, consent: bool) -> Option<Personal> {
    let raw = format!(
        "{} {} {} {}",
        if consent && bare_licence(&field.name) {
            ""
        } else {
            &field.name
        },
        if consent && bare_licence(&field.id) {
            ""
        } else {
            &field.id
        },
        field.autocomplete,
        field.label
    );
    let words = raw.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| words.contains(w));
    if field.kind == "file" || document_label || names_document(&raw) {
        Some(Personal::IdentityDocument)
    } else if field.kind == "password" {
        None
    } else if has(&["birth", "dob", "bday"]) {
        Some(Personal::DateOfBirth)
    } else if field.kind == "email" || has(&["email", "e-mail"]) {
        Some(Personal::Email)
    } else if field.kind == "tel"
        || field.autocomplete.starts_with("tel")
        || has(&["phone", "mobile"])
    {
        Some(Personal::Phone)
    } else if has(&["address", "street", "suburb", "postcode", "postal", "zip"]) {
        Some(Personal::Address)
    } else if has(&["name", "given", "surname"])
        && !has(&[
            "business",
            "company",
            "organisation",
            "organization",
            "username",
        ])
    {
        Some(Personal::Name)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
