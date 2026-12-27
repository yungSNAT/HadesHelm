// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Files and the terminal.

pub mod bundle;
pub mod drafts;
pub mod exposure;
pub mod prompt;
pub mod register;
mod replace;
pub mod state;

/// `path` for a message, with control, bidirectional and invisible characters escaped, so a
/// file or folder name cannot drive the terminal or forge a line.
pub(crate) fn shown(path: &std::path::Path) -> String {
    crate::core::printable(&path.display().to_string(), false)
}
