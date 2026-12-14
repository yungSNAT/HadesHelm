// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Replacing a file by renaming a finished copy over it in the same folder.

use std::{fs, io, path::Path};

/// Rename `from` over `to`, both in `dir`. On Unix the caller flushes `dir` afterwards.
#[cfg(not(windows))]
pub(crate) fn replace(dir: &Path, from: &str, to: &str) -> io::Result<()> {
    fs::rename(dir.join(from), dir.join(to))
}

/// Rename `from` over `to`, both in `dir`, written through to disk before this returns:
/// `replace_atomic` uses MoveFileExW with MOVEFILE_WRITE_THROUGH, which std's rename does not.
#[cfg(windows)]
pub(crate) fn replace(dir: &Path, from: &str, to: &str) -> io::Result<()> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    // A canonical parent lets a long path through without following a link at either name.
    // Some volumes cannot give one; the path as given still works there unless it is long.
    let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    atomicwrites::replace_atomic(&dir.join(from), &dir.join(to))
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;

    use super::replace;

    #[test]
    fn a_file_is_replaced_in_a_folder_past_the_windows_path_limit() {
        let root = tempfile::tempdir().unwrap();
        let dir = (0..30).fold(root.path().to_path_buf(), |dir, _| dir.join("a".repeat(10)));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("new"), "new").unwrap();
        fs::write(dir.join("old"), "old").unwrap();
        replace(&dir, "new", "old").unwrap();
        assert_eq!(fs::read_to_string(dir.join("old")).unwrap(), "new");
        assert!(!dir.join("new").exists());
    }
}
