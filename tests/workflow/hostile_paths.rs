// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Messages that name a folder, or repeat what was typed, cannot drive the terminal.

use super::*;

/// A folder name holding characters a terminal acts on, and how HadesHelm shows it. Windows
/// refuses control characters in a name, so there it holds only a bidirectional override.
#[cfg(unix)]
const FOLDER: (&str, &str) = (
    "x\u{1b}[2J\nerror: forged\u{202e}",
    r"x\u{1b}[2J\u{a}error: forged\u{202e}",
);
#[cfg(not(unix))]
const FOLDER: (&str, &str) = ("x\u{202e}", r"x\u{202e}");

/// Check that `out` exited with `code` and that each stream in `named` shows `shown`, with
/// nothing raw in either stream.
fn assert_escaped(out: &Output, code: i32, shown: &str, named: &[&Vec<u8>]) {
    let all = text(&out.stdout) + &text(&out.stderr);
    assert_eq!(out.status.code(), Some(code), "{all:?}");
    assert!(!all.contains(['\u{1b}', '\u{202e}']), "{all:?}");
    assert!(
        !all.to_lowercase().contains("\nerror: forged"),
        "a line is forged: {all:?}"
    );
    for stream in named {
        assert!(text(stream).contains(shown), "{all:?}");
    }
}

#[test]
fn a_hostile_data_folder_is_escaped_wherever_it_is_named() {
    let tmp = tempfile::tempdir().unwrap();
    let (raw, shown) = FOLDER;
    let home = tmp.path().join(raw);
    let on_stdout = |out: &Output| assert_escaped(out, 0, shown, &[&out.stdout]);
    let on_both = |out: &Output| assert_escaped(out, 0, shown, &[&out.stdout, &out.stderr]);
    let refused = |out: &Output| assert_escaped(out, 1, shown, &[&out.stderr]);

    refused(&with_passphrase(&home, &["sent", "HH-ABCDE"]));
    on_stdout(&hadeshelm(&home, &["forget", "--no-passphrase"], ""));
    let answers = init_answers(PASSPHRASE);
    on_stdout(&hadeshelm(&home, &["init", "--passphrase-stdin"], &answers));
    refused(&hadeshelm(&home, &["init", "--passphrase-stdin"], &answers));

    // Default names with a fixed date, so `forget` finds them and midnight changes nothing.
    let export = home.join("hadeshelm-export-2026-12-25.toml");
    let args = ["export", "--out", export.to_str().unwrap()];
    on_both(&with_passphrase(&home, &args));
    refused(&with_passphrase(&home, &args)); // its manifest is there
    let (manifest, aside) = (export.with_extension("toml.sha256"), tmp.path().join("m"));
    fs::rename(&manifest, &aside).unwrap();
    refused(&with_passphrase(&home, &args)); // the export is there
    fs::rename(&aside, &manifest).unwrap();

    let draft = with_passphrase(&home, &["draft", "--entry", "cotality-au"]);
    on_stdout(&draft);
    let drafted = text(&draft.stdout);
    let (_, tag) = drafted.rsplit_once("hadeshelm sent ").unwrap();
    let tag = tag.lines().next().unwrap();
    let bundle = home.join(format!("hadeshelm-escalation-{tag}-2026-12-25"));
    let bundle = bundle.to_str().unwrap();
    let args = ["export", "--escalation", tag, "--out", bundle];
    on_both(&with_passphrase(&home, &args));
    refused(&with_passphrase(&home, &args));

    fs::write(home.join("state.lock"), "").unwrap();
    refused(&with_passphrase(&home, &["sent", tag]));
    fs::remove_file(home.join("state.lock")).unwrap();

    // The list, then each deletion: the state, the export and its manifest, bundle, drafts.
    let forgot = with_passphrase(&home, &["forget", "--yes"]);
    on_stdout(&forgot);
    let listed = text(&forgot.stdout);
    assert_eq!(listed.matches(shown).count(), 10, "{listed:?}");
    assert!(!home.exists());

    fs::create_dir(&home).unwrap();
    fs::write(home.join("state.age"), "not an age file").unwrap();
    refused(&with_passphrase(&home, &["sent", tag]));
}

#[test]
fn a_hostile_drafts_folder_is_escaped_when_a_redraft_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let (raw, shown) = FOLDER;
    let out = tmp.path().join(raw);
    init(&home);
    let args = [
        "draft",
        "--entry",
        "cotality-au",
        "--out",
        out.to_str().unwrap(),
    ];
    done(&with_passphrase(&home, &args));
    let [draft] = emls(&out).try_into().unwrap();
    fs::write(&draft, "the user's edit").unwrap();
    let refused = with_passphrase(&home, &args);
    assert_escaped(&refused, 1, shown, &[&refused.stderr]);
    assert_eq!(fs::read_to_string(&draft).unwrap(), "the user's edit");
}

#[test]
fn a_typed_name_is_escaped_where_it_is_refused() {
    let home = tempfile::tempdir().unwrap();
    init(home.path());
    // A tag is shown in capitals, so the typed text is already in them.
    let typed = "X\u{1b}[2J\nERROR: FORGED\u{202e}";
    let shown = r"X\u{1b}[2J\u{a}ERROR: FORGED\u{202e}";
    for args in [
        &["plan", "--entry", typed][..],
        &["plan", "--pack", typed],
        &["plan", "--entry", "cotality-au", "--exclude-entry", typed],
        &["checklist", "done", typed],
        &["sent", typed],
        &["export", "--escalation", typed],
    ] {
        let input = format!("{PASSPHRASE}\n");
        let mut args = args.to_vec();
        if args[0] != "plan" {
            args.push("--passphrase-stdin");
        }
        let out = hadeshelm(home.path(), &args, &input);
        assert_escaped(&out, 1, shown, &[&out.stderr]);
    }
}
