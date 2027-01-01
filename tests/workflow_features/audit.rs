// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `audit` end to end: the vault, plaintext exports and their manifests.

use super::*;

use hadeshelm::core::audit::{self, AuditKind};
use hadeshelm::core::profile::Profile;
use hadeshelm::core::sha256;
use hadeshelm::core::tracker::State;

#[test]
fn an_interrupted_passphrase_stops_audit_and_escalation_before_reading_the_vault() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        &["audit", "--passphrase-stdin"][..],
        &["export", "--escalation", "HH-7K3QX", "--passphrase-stdin"],
    ] {
        let out = hadeshelm(home.path(), args, "");
        assert!(!out.status.success());
        assert!(text(&out.stderr).contains("input ended"));
        assert!(out.stdout.is_empty());
    }
    assert!(home.path().read_dir().unwrap().next().is_none());
}

#[test]
fn audit_verifies_encrypted_vault_empty_and_populated_states() {
    let tmp = tempfile::tempdir().unwrap();
    let empty_home = tmp.path().join("empty");
    init(&empty_home);
    let pass = format!("{PASSPHRASE}\n");
    let empty_audit = hadeshelm(&empty_home, &["audit", "--passphrase-stdin"], &pass);
    assert_eq!(
        empty_audit.status.code(),
        Some(0),
        "{}",
        text(&empty_audit.stderr)
    );
    assert!(text(&empty_audit.stdout).contains("Audit chain: empty (0 recorded events"));

    let home = tmp.path().join("home");
    let (_tag, pass) = setup_escalated_vault(&home);
    let audit_list = hadeshelm(&home, &["audit", "--list", "--passphrase-stdin"], &pass);
    assert_eq!(
        audit_list.status.code(),
        Some(0),
        "{}",
        text(&audit_list.stderr)
    );
    let list_out = text(&audit_list.stdout);
    assert!(list_out.contains("Audit chain OK: 3 events (1 escalations)"));
    assert!(list_out.contains("escalation"));

    let audit_json = hadeshelm(
        &home,
        &["audit", "--list", "--json", "--passphrase-stdin"],
        &pass,
    );
    assert_eq!(audit_json.status.code(), Some(0));
    let parsed: serde_json::Value = serde_json::from_slice(&audit_json.stdout).unwrap();
    assert_eq!(parsed["chain_verified"], true);
    assert_eq!(parsed["audit_entries_present"], true);
    assert_eq!(parsed["count"], 3);
    assert_eq!(parsed["escalations"], 1);
}

#[test]
fn audit_verifies_plaintext_export_manifest_presence_and_flag_conflict() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let (_tag, pass) = setup_escalated_vault(&home);

    let export_path = tmp.path().join("backup.toml");
    let manifest_path = tmp.path().join("backup.toml.sha256");
    let exp = hadeshelm(
        &home,
        &[
            "export",
            "--out",
            export_path.to_str().unwrap(),
            "--passphrase-stdin",
        ],
        &pass,
    );
    assert_eq!(exp.status.code(), Some(0), "{}", text(&exp.stderr));
    assert!(manifest_path.is_file());

    let verify_exp = hadeshelm(
        &home,
        &["audit", "--export", export_path.to_str().unwrap(), "--json"],
        "",
    );
    assert_eq!(
        verify_exp.status.code(),
        Some(0),
        "{}",
        text(&verify_exp.stderr)
    );
    let exp_json: serde_json::Value = serde_json::from_slice(&verify_exp.stdout).unwrap();
    assert_eq!(
        (
            &exp_json["manifest_present"],
            &exp_json["manifest_verified"]
        ),
        (&true.into(), &true.into())
    );

    let audit = || {
        done(&hadeshelm(
            &home,
            &["audit", "--export", export_path.to_str().unwrap()],
            "",
        ))
    };
    assert!(audit().contains("Companion manifest OK:"));
    fs::remove_file(&manifest_path).unwrap();
    assert!(audit().contains("Companion manifest: absent"));
}

#[test]
fn audit_rejects_export_and_manifest_flags_together() {
    let tmp = tempfile::tempdir().unwrap();
    let conflict = hadeshelm(
        tmp.path(),
        &[
            "audit",
            "--export",
            "backup.toml",
            "--manifest",
            "other.sha256",
        ],
        "",
    );
    assert_eq!(conflict.status.code(), Some(2));
}

#[test]
fn audit_export_cli_accepts_early_format_2_days() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    init(&home);
    let pass = format!("{PASSPHRASE}\n");
    let drafted = hadeshelm(
        &home,
        &[
            "draft",
            "--entry",
            "equifax-au",
            "--lever",
            "s20r-access",
            "--passphrase-stdin",
        ],
        &pass,
    );
    assert_eq!(drafted.status.code(), Some(0), "{}", text(&drafted.stderr));
    let tag = extract_tag(&text(&drafted.stdout));
    let sent = hadeshelm(&home, &["sent", &tag, "--passphrase-stdin"], &pass);
    assert_eq!(sent.status.code(), Some(0), "{}", text(&sent.stderr));

    let export_path = tmp.path().join("legacy-days.toml");
    let exp = hadeshelm(
        &home,
        &[
            "export",
            "--out",
            export_path.to_str().unwrap(),
            "--passphrase-stdin",
        ],
        &pass,
    );
    assert_eq!(exp.status.code(), Some(0), "{}", text(&exp.stderr));
    fs::remove_file(tmp.path().join("legacy-days.toml.sha256")).unwrap();
    let raw = fs::read_to_string(&export_path).unwrap();
    let legacy = raw.replacen("days-after = 10", "days = 10", 1);
    assert!(legacy.contains("\ndays = 10\n"), "{legacy}");
    fs::write(&export_path, legacy).unwrap();

    let verify = hadeshelm(
        &home,
        &["audit", "--export", export_path.to_str().unwrap(), "--json"],
        "",
    );
    assert_eq!(verify.status.code(), Some(0), "{}", text(&verify.stderr));
    let parsed: serde_json::Value = serde_json::from_slice(&verify.stdout).unwrap();
    assert_eq!(parsed["chain_verified"], true);
    assert_eq!(parsed["count"], 1);
}

#[test]
fn audit_list_escapes_terminal_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let mut state = State::new(Profile::default());
    audit::append(
        &mut state.audit,
        jiff::civil::date(2026, 11, 2),
        "tag\u{1b}[2J",
        "entry\u{1b}[31m",
        AuditKind::Sent,
        "detail\u{1b}]0;x\u{7}\nforged".to_owned(),
    );
    let summary = audit::verify_chain(&state.audit).unwrap();
    let export_path = tmp.path().join("hostile.toml");
    let export_bytes = toml::to_string(&state).unwrap();
    fs::write(&export_path, &export_bytes).unwrap();
    let digest = sha256(export_bytes.as_bytes());
    let manifest_path = tmp.path().join("hostile.toml.sha256");
    fs::write(
        &manifest_path,
        audit::format_manifest("2026-11-02", &summary, &[("hostile.toml", &digest)]),
    )
    .unwrap();

    let out = hadeshelm(
        tmp.path(),
        &["audit", "--export", export_path.to_str().unwrap(), "--list"],
        "",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Companion manifest OK:"), "{stdout:?}");
    assert!(!stdout.contains(['\u{1b}', '\u{7}']), "{stdout:?}");
    for shown in [
        r"tag\u{1b}[2J",
        r"entry\u{1b}[31m",
        r"detail\u{1b}]0;x\u{7}\u{a}forged",
    ] {
        assert!(stdout.contains(shown), "missing {shown:?}: {stdout:?}");
    }
}

#[test]
fn audit_manifest_escapes_unsafe_control_and_bidi_filenames() {
    let tmp = tempfile::tempdir().unwrap();
    let digest = "a".repeat(64);
    let cases = [
        (
            "osc.sha256",
            format!("{digest}  bad\u{1b}]0;x\u{7}.toml\n"),
            r"bad\u{1b}]0;x\u{7}.toml",
        ),
        (
            "bidi.sha256",
            format!("{digest}  bad\u{202e}\u{200b}txt.toml\n"),
            r"bad\u{202e}\u{200b}txt.toml",
        ),
    ];
    for (file, body, expected) in cases {
        let path = tmp.path().join(file);
        fs::write(&path, body).unwrap();
        let out = hadeshelm(
            tmp.path(),
            &["audit", "--manifest", path.to_str().unwrap()],
            "",
        );
        assert_eq!(out.status.code(), Some(1));
        let stderr = text(&out.stderr);
        assert!(
            !stderr.contains(['\u{1b}', '\u{7}', '\u{202e}', '\u{200b}']),
            "{stderr:?}"
        );
        assert!(
            stderr.contains(expected),
            "missing {expected:?}: {stderr:?}"
        );
    }
}

#[test]
fn audit_json_escapes_c1_bidi_and_line_separator_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let mut state = State::new(Profile::default());
    audit::append(
        &mut state.audit,
        jiff::civil::date(2026, 11, 2),
        "tag\u{85}",
        "entry\u{202e}",
        AuditKind::Sent,
        "detail\u{2028}\u{200b}".to_owned(),
    );
    let dir = tmp.path().join("dir-\u{202e}");
    fs::create_dir_all(&dir).unwrap();
    let export_path = dir.join("export.toml");
    let export_bytes = toml::to_string(&state).unwrap();
    fs::write(&export_path, &export_bytes).unwrap();
    let manifest_path = dir.join("export.toml.sha256");
    let summary = audit::verify_chain(&state.audit).unwrap();
    let digest = sha256(export_bytes.as_bytes());
    fs::write(
        &manifest_path,
        audit::format_manifest("2026-11-02", &summary, &[("export.toml", &digest)]),
    )
    .unwrap();

    let out = hadeshelm(
        tmp.path(),
        &[
            "audit",
            "--export",
            export_path.to_str().unwrap(),
            "--list",
            "--json",
        ],
        "",
    );
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(
        !stdout.contains(['\u{85}', '\u{202e}', '\u{2028}', '\u{200b}']),
        "{stdout:?}"
    );
    let parsed: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(parsed["entries"][0]["tag"], r"tag\u{85}");
    assert_eq!(parsed["entries"][0]["entry"], r"entry\u{202e}");
    assert_eq!(parsed["entries"][0]["detail"], r"detail\u{2028}\u{200b}");
    let mpath = parsed["manifest"]["path"].as_str().unwrap();
    assert!(mpath.contains(r"dir-\u{202e}"), "{mpath:?}");
}
