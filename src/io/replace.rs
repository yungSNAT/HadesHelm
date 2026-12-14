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
/// MoveFileExW cannot replace a file another program holds open, even one that allows it, so
/// then std's rename replaces it as it did before, without write-through. If that fails too,
/// the first error is returned, so a caller retries it as a file held open.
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
    let (from, to) = (dir.join(from), dir.join(to));
    atomicwrites::replace_atomic(&from, &to).or_else(|e| match e.kind() {
        io::ErrorKind::PermissionDenied => fs::rename(&from, &to).map_err(|_| e),
        _ => Err(e),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use std::{fs, io};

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

    #[test]
    fn a_file_another_program_holds_open_is_still_replaced() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("new"), "new").unwrap();
        fs::write(dir.path().join("old"), "old").unwrap();
        // std opens a file with read, write and delete sharing, as most readers do.
        let held = fs::File::open(dir.path().join("old")).unwrap();
        replace(dir.path(), "new", "old").unwrap();
        drop(held);
        assert_eq!(fs::read_to_string(dir.path().join("old")).unwrap(), "new");
    }

    #[test]
    fn a_missing_folder_is_reported_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        let error = replace(&dir.path().join("missing"), "new", "old").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
