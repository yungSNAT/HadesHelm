// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

#![no_main]
//! A saved or fetched page, which a stranger's site wrote, through every reader
//! `registry check-form` and the weekly check run on it.

use std::collections::HashSet;

use hadeshelm::core::{form, html};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|page: &str| {
    let _ = form::read(page).personal();
    let names = html::field_names(page);
    // The weekly check compares these as a set: each name once, none empty.
    let unique: HashSet<&String> = names.iter().collect();
    assert!(
        unique.len() == names.len() && !unique.contains(&String::new()),
        "{names:?}"
    );
    let _ = html::main_text(page);
    let _ = html::cloudflare_emails(page);
});
