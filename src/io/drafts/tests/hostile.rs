// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Folder names and manifests HadesHelm did not write.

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

#[test]
fn writing_stops_before_replacing_a_readable_manifest() {
    let tmp = tempfile::tempdir().expect("test directory");
    let drafts = private_folder(tmp.path());
    let draft = write(&drafts, NAME, "letter").expect("existing draft");
    let manifest = drafts.join(MANIFEST);
    let original = fs::read_to_string(&manifest).expect("original record");
    let next = "b-HH-22222.eml";
    let extra = format!("{} {next}\n", sha256(b"another"));
    let filler = " c-HH-33333.eml\n";

    // The reader retains unknown record prefixes. Use one to reach the byte boundary.
    let room = MAX_MANIFEST as usize - original.len() - filler.len() - extra.len();
    let before = |size| format!("{original}{}{filler}", "x".repeat(size));
    let full = before(room + 1);
    fs::write(&manifest, &full).expect("manifest with one byte too little space");
    let error = write(&drafts, next, "another").expect_err("one byte over the limit");
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(error.to_string().contains("exceeds the 5 MiB limit"));
    assert_eq!(
        fs::read_to_string(&manifest).expect("preserved manifest"),
        full
    );
    assert_eq!(
        fs::read_to_string(&draft).expect("preserved draft"),
        "letter"
    );
    assert!(!drafts.join(next).exists());
    assert_eq!(
        fs::read_dir(&drafts).expect("no temporary files").count(),
        2
    );

    fs::write(&manifest, before(room)).expect("manifest with exactly enough space");
    write(&drafts, next, "another").expect("the exact limit is permitted");
    assert_eq!(
        fs::metadata(&manifest).expect("manifest length").len(),
        MAX_MANIFEST
    );
    assert_eq!(
        read_manifest(&drafts).expect("read back all records").len(),
        3
    );
}

#[test]
fn a_manifest_over_the_limit_is_refused_and_left_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let drafts = private_folder(tmp.path());
    let draft = write(&drafts, NAME, "letter").unwrap();
    let manifest = drafts.join(MANIFEST);
    let record = fs::read_to_string(&manifest).unwrap();
    let padded = |len: u64| record.clone() + &"\n".repeat(len as usize - record.len());

    fs::write(&manifest, padded(MAX_MANIFEST + 1)).unwrap();
    for error in [
        read_manifest(&drafts).unwrap_err(),
        write(&drafts, "b-HH-22222.eml", "another").unwrap_err(),
        clean(&drafts, true).unwrap_err(),
    ] {
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("exceeds the 5 MiB limit"));
    }
    assert_eq!(fs::read_to_string(&draft).unwrap(), "letter");
    assert_eq!(fs::metadata(&manifest).unwrap().len(), MAX_MANIFEST + 1);

    fs::write(&manifest, padded(MAX_MANIFEST)).unwrap();
    assert_eq!(clean(&drafts, true).unwrap().deleted, 1);
    assert!(!drafts.exists());
}
