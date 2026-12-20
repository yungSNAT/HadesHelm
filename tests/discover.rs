// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `discover --mbox`: an invented mailbox, read from headers alone, offline and read-only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/mbox/invented.mbox"
);
/// Strings the fixture puts in bodies, subjects, recipients, sender names and the parts of
/// addresses before the `@`.
const MARKERS: [&str; 5] = [
    "bodymarker",
    "subjectmarker",
    "rcptmarker",
    "namemarker",
    "localmarker",
];

/// Run hadeshelm in `dir` with `HADESHELM_HOME` set to `home`.
fn run_in(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hadeshelm"))
        .args(args)
        .current_dir(dir)
        .env("HADESHELM_HOME", home)
        .output()
        .expect("run hadeshelm")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The names in `dir` and its subfolders, sorted.
fn names(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        if path.is_dir() {
            found.extend(names(&path));
        }
        found.push(path);
    }
    found.sort();
    found
}

#[test]
fn discover_lists_register_entries_and_unrecognised_bulk_senders() {
    let home = tempfile::tempdir().unwrap();
    let out = run_in(home.path(), home.path(), &["discover", "--mbox", FIXTURE]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with(
        "Register entries whose domains appear in these headers:\nentry   seek-au: SEEK (3 messages)\n"
    ));
    assert!(stdout.contains("\nsender  news.shop.example (4 messages)\n"));
    assert!(stdout.contains("hadeshelm plan --entry seek-au --entry coles-au"));
    let out = run_in(
        home.path(),
        home.path(),
        &["discover", "--mbox", FIXTURE, "--json"],
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["messages"], 20);
    assert_eq!(json["entries"][0]["id"], "seek-au");
}

/// Property (b): the report holds domains and counts only. Nothing from a body, subject,
/// recipient, sender name or local part reaches any output format or standard error.
#[test]
fn discover_output_holds_domains_and_counts_only() {
    let home = tempfile::tempdir().unwrap();
    let fixture = fs::read_to_string(FIXTURE).unwrap().to_lowercase();
    for marker in MARKERS {
        assert!(fixture.contains(marker), "the fixture holds {marker}");
    }
    for json in [false, true] {
        let mut args = vec!["discover", "--mbox", FIXTURE];
        if json {
            args.push("--json");
        }
        let out = run_in(home.path(), home.path(), &args);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        let all = format!("{}{}", text(&out.stdout), text(&out.stderr)).to_lowercase();
        for marker in
            MARKERS
                .iter()
                .chain(&["fake.example", "comment.example", "home.invalid", "@"])
        {
            assert!(!all.contains(marker), "{marker} in {all}");
        }
    }
}

/// Property (a): the mailbox is opened read-only and left as it was, nothing is written
/// anywhere, and the code that reads it has no network or file-writing call.
#[test]
fn discover_opens_the_mailbox_read_only_and_writes_nothing() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let mbox = work.path().join("saved.mbox");
    fs::copy(FIXTURE, &mbox).unwrap();
    let mut permissions = fs::metadata(&mbox).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&mbox, permissions.clone()).unwrap();
    let before = (
        fs::read(&mbox).unwrap(),
        fs::metadata(&mbox).unwrap().modified().unwrap(),
    );
    let listed = names(work.path());
    for json in [false, true] {
        let mut args = vec!["discover", "--mbox", "saved.mbox"];
        if json {
            args.push("--json");
        }
        let out = run_in(work.path(), home.path(), &args);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    }
    let after = (
        fs::read(&mbox).unwrap(),
        fs::metadata(&mbox).unwrap().modified().unwrap(),
    );
    assert!(before == after, "the mailbox changed");
    assert_eq!(names(work.path()), listed);
    assert_eq!(names(home.path()), Vec::<PathBuf>::new());
    #[allow(clippy::permissions_set_readonly_false)] // lets the temporary folder go
    permissions.set_readonly(false);
    fs::set_permissions(&mbox, permissions).unwrap();
    for source in [
        include_str!("../src/core/mbox.rs"),
        include_str!("../src/cli/discovering.rs"),
    ] {
        for call in [
            "std::net",
            "TcpStream",
            "UdpSocket",
            "ToSocketAddrs",
            "OpenOptions",
            "File::create",
            "fs::write",
            "create_dir",
            "remove_file",
            "rename(",
        ] {
            assert!(!source.contains(call), "{call}");
        }
    }
}

#[test]
fn discover_fails_cleanly_on_a_missing_or_binary_file() {
    let home = tempfile::tempdir().unwrap();
    let binary = home.path().join("binary.mbox");
    fs::write(&binary, b"\x89PNG\r\n\x1a\n\x00\x00\xff").unwrap();
    for (file, why) in [
        ("missing.mbox", "cannot read the mailbox file: "),
        (
            "binary.mbox",
            "cannot read the mailbox file: not an mbox file",
        ),
    ] {
        let out = run_in(home.path(), home.path(), &["discover", "--mbox", file]);
        assert_eq!(out.status.code(), Some(1), "{file}");
        assert!(
            text(&out.stderr).starts_with(&format!("error: {why}")),
            "{file}"
        );
        assert!(out.stdout.is_empty(), "{file}");
    }
    let out = run_in(home.path(), home.path(), &["discover"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn discover_is_in_the_help_with_what_it_reads() {
    let home = tempfile::tempdir().unwrap();
    let out = run_in(home.path(), home.path(), &["--help"]);
    assert!(text(&out.stdout).contains("discover"));
    let out = run_in(home.path(), home.path(), &["discover", "--help"]);
    let help = text(&out.stdout);
    for words in [
        "From and List-Unsubscribe",
        "read-only",
        "writes nothing",
        "--mbox <FILE>",
    ] {
        assert!(help.contains(words), "{words} in {help}");
    }
}
