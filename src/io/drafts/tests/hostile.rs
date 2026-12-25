// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Folder names HadesHelm did not choose.

use super::migration::private_folder;
use super::*;

const NAME: &str = "a-HH-11111.eml";

#[test]
fn errors_escape_the_folder_they_name() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join("x\u{202e}");
    fs::create_dir(&parent).unwrap();
    let drafts = private_folder(&parent);
    let assert_escaped = |error: io::Error, says: &str| {
        let error = error.to_string();
        assert!(error.contains(says), "{error:?}");
        assert!(error.contains(r"x\u{202e}"), "{error:?}");
        assert!(!error.contains('\u{202e}'), "{error:?}");
    };

    let path = write(&drafts, NAME, "letter").unwrap();
    let again = write(&drafts, NAME, "letter").unwrap_err();
    assert_escaped(again, "already exists");
    let unlinked = link_failure(io::ErrorKind::Unsupported.into(), &path);
    assert_escaped(unlinked, "could not create");
    // A folder with something in it stands where the superseded copy should be.
    let removal = StagedRemoval {
        original: path,
        backup: Some(drafts.clone()),
        committed: true,
    };
    assert_escaped(removal.discard().unwrap_err(), "could not remove");

    fs::write(drafts.join(LEGACY_MANIFEST), "").unwrap();
    assert_escaped(read_manifest(&drafts).unwrap_err(), "both draft manifests");
    fs::remove_file(drafts.join(MANIFEST)).unwrap();
    fs::create_dir(drafts.join(MANIFEST)).unwrap();
    assert_escaped(read_manifest(&drafts).unwrap_err(), "is not a plain file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
        assert_escaped(check_private(&parent).unwrap_err(), "chmod 700");
    }
}
