// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Exported-state and manifest verification.

use super::*;

#[test]
fn verify_export_validates_schema_and_redacts_pii() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing.toml");
    assert!(
        verify_export_file(&missing)
            .unwrap_err()
            .contains("cannot read export")
    );
    assert!(
        verify_manifest_file(&missing)
            .unwrap_err()
            .contains("cannot read manifest")
    );
    let escaped_err = verify_manifest_file(&tmp.path().join("bad\u{202e}.toml")).unwrap_err();
    assert!(
        escaped_err.contains("cannot read manifest"),
        "{escaped_err}"
    );
    assert!(escaped_err.contains(r"bad\u{202e}.toml"), "{escaped_err}");
    assert!(!escaped_err.contains('\u{202e}'), "{escaped_err}");

    let bad_utf8 = tmp.path().join("bad-utf8.toml");
    fs::write(&bad_utf8, [0xff, 0xfe]).unwrap();
    assert!(
        verify_export_file(&bad_utf8)
            .unwrap_err()
            .contains("not valid UTF-8")
    );

    let unrelated = tmp.path().join("unrelated.toml");
    fs::write(&unrelated, "unrelated = \"SENTINEL-PII-99887766\"\n").unwrap();
    let err = verify_export_file(&unrelated).unwrap_err();
    assert!(err.contains("not a valid HadesHelm state export"), "{err}");
    assert!(!err.contains("SENTINEL-PII-99887766"), "PII leaked: {err}");

    let bad_fmt = tmp.path().join("bad-format.toml");
    fs::write(&bad_fmt, "format = 99\n[profile]\nfull_name = \"Alex\"\n").unwrap();
    assert!(
        verify_export_file(&bad_fmt)
            .unwrap_err()
            .contains("unsupported state format 99")
    );
}

#[test]
fn verify_export_binds_companion_manifest_and_detects_tampering() {
    let tmp = tempfile::tempdir().unwrap();
    let state = sample_state();
    let export_path = tmp.path().join("export.toml");
    let text = toml::to_string(&state).unwrap();
    fs::write(&export_path, &text).unwrap();
    assert!(verify_export_file(&export_path).unwrap().manifest.is_none());

    let summary = audit::verify_chain(&state.audit).unwrap();
    let digest = sha256(text.as_bytes());
    let companion = manifest_path(&export_path);
    fs::write(
        &companion,
        audit::format_manifest("2026-11-24", &summary, &[("export.toml", &digest)]),
    )
    .unwrap();
    assert!(verify_export_file(&export_path).unwrap().manifest.is_some());

    fs::write(&export_path, text.replace("mode=initial", "mode=forged")).unwrap();
    assert!(
        verify_export_file(&export_path)
            .unwrap_err()
            .contains("content modified")
    );
}

#[test]
fn manifest_checks_reject_non_regular_manifests_and_unbound_companions() {
    let tmp = tempfile::tempdir().unwrap();
    let dir_manifest = tmp.path().join("dir.sha256");
    fs::create_dir(&dir_manifest).unwrap();
    assert!(
        verify_manifest_file(&dir_manifest)
            .unwrap_err()
            .contains("not a regular file")
    );

    let state = sample_state();
    let export_path = tmp.path().join("export.toml");
    let other_path = tmp.path().join("other.toml");
    fs::write(&export_path, toml::to_string(&state).unwrap()).unwrap();
    fs::write(&other_path, "unrelated").unwrap();

    let summary = audit::verify_chain(&state.audit).unwrap();
    let other_sha = sha256(b"unrelated");
    let companion = manifest_path(&export_path);
    fs::write(
        &companion,
        audit::format_manifest("2026-11-24", &summary, &[("other.toml", &other_sha)]),
    )
    .unwrap();
    assert!(
        verify_export_file(&export_path)
            .unwrap_err()
            .contains("does not cover export.toml")
    );
}

#[test]
fn verify_export_accepts_early_format_2_days_and_rejects_malformed_toml() {
    let tmp = tempfile::tempdir().unwrap();
    let mut state = sample_state();
    state.messages[0].requests = vec![
        Request::new(Lever::S20rAccess),
        Request::new(Lever::S20tCorrection),
    ];
    let text = toml::to_string(&state).unwrap();
    let early = text.replacen("days-after = 10", "days = 10", 1).replacen(
        "days-starting = 30",
        "days = 30",
        1,
    );
    assert_eq!(early.matches("\ndays = ").count(), 2, "{early}");

    let export_path = tmp.path().join("early-format-2.toml");
    fs::write(&export_path, &early).unwrap();
    let summary = audit::verify_chain(&state.audit).unwrap();
    let digest = sha256(early.as_bytes());
    fs::write(
        manifest_path(&export_path),
        audit::format_manifest("2026-11-25", &summary, &[("early-format-2.toml", &digest)]),
    )
    .unwrap();
    let checked = verify_export_file(&export_path).expect("early format-2 days export verifies");
    assert_eq!(checked.summary, summary);
    assert!(checked.manifest.is_some());

    // Early format-2 export with an unknown field still fails cleanly without leaking PII.
    let early_bad = tmp.path().join("early-bad.toml");
    fs::write(
        &early_bad,
        format!("{early}\nextra = \"SENTINEL-PII-EARLY\"\n"),
    )
    .unwrap();
    let err = verify_export_file(&early_bad).unwrap_err();
    assert!(err.contains("not a valid HadesHelm state export"), "{err}");
    assert!(!err.contains("SENTINEL-PII-EARLY"), "PII leaked: {err}");

    // Syntactically malformed TOML is also rejected and redacted.
    let malformed = tmp.path().join("malformed.toml");
    fs::write(&malformed, "format = [\"SENTINEL-SYNTAX-PII\"\n").unwrap();
    let err = verify_export_file(&malformed).unwrap_err();
    assert!(err.contains("not a valid HadesHelm state export"), "{err}");
    assert!(!err.contains("SENTINEL-SYNTAX-PII"), "PII leaked: {err}");
}

#[test]
fn listed_file_reads_enforce_size_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let summary = audit::verify_chain(&sample_state().audit).unwrap();

    // 2 MiB listed file rejected against a 1 MiB limit, naming file and limit.
    let big_bytes = vec![b'a'; 2 * 1024 * 1024];
    fs::write(tmp.path().join("large.toml"), &big_bytes).unwrap();
    let big_manifest = tmp.path().join("large.sha256");
    let big_sha = sha256(&big_bytes);
    fs::write(
        &big_manifest,
        audit::format_manifest("2026-12-24", &summary, &[("large.toml", &big_sha)]),
    )
    .unwrap();
    let err = verify::verify_manifest_entries(&big_manifest, None, 1024 * 1024).unwrap_err();
    assert!(err.contains("large.toml") && err.contains("1 MiB"), "{err}");

    // 1 KiB listed file verifies cleanly under the same 1 MiB limit.
    let small_bytes = vec![b'b'; 1024];
    fs::write(tmp.path().join("small.toml"), &small_bytes).unwrap();
    let small_manifest = tmp.path().join("small.sha256");
    let small_sha = sha256(&small_bytes);
    fs::write(
        &small_manifest,
        audit::format_manifest("2026-12-24", &summary, &[("small.toml", &small_sha)]),
    )
    .unwrap();
    let checked = verify::verify_manifest_entries(&small_manifest, None, 1024 * 1024).unwrap();
    assert_eq!(checked.files, vec!["small.toml"]);
}

#[test]
fn manifest_reads_enforce_size_limits() {
    let tmp = tempfile::tempdir().unwrap();
    let summary = audit::verify_chain(&sample_state().audit).unwrap();
    let small_bytes = vec![b'b'; 1024];
    fs::write(tmp.path().join("small.toml"), &small_bytes).unwrap();
    let small_sha = sha256(&small_bytes);
    let base_manifest =
        audit::format_manifest("2026-12-24", &summary, &[("small.toml", &small_sha)]);
    let pad_len = MAX_MANIFEST as usize - base_manifest.len() - 2; // leading "# "

    let exact_manifest = tmp.path().join("exact.sha256");
    fs::write(
        &exact_manifest,
        format!("{base_manifest}# {}", "x".repeat(pad_len)),
    )
    .unwrap();
    assert_eq!(fs::metadata(&exact_manifest).unwrap().len(), MAX_MANIFEST);
    let exact = verify::verify_manifest_entries(&exact_manifest, None, 1024 * 1024).unwrap();
    assert_eq!(exact.files, vec!["small.toml"]);

    let over_manifest = tmp.path().join("over.sha256");
    fs::write(
        &over_manifest,
        format!("{base_manifest}# {}", "x".repeat(pad_len + 1)),
    )
    .unwrap();
    assert_eq!(
        fs::metadata(&over_manifest).unwrap().len(),
        MAX_MANIFEST + 1
    );
    let err = verify::verify_manifest_entries(&over_manifest, None, 1024 * 1024).unwrap_err();
    assert!(
        err.contains("over.sha256") && err.contains("64 KiB"),
        "{err}"
    );

    // Oversized manifest inside an escalation bundle dir is skipped safely by forget discovery.
    let bundle_dir = tmp.path().join("hadeshelm-escalation-HH-OVER1-2026-12-24");
    fs::create_dir(&bundle_dir).unwrap();
    fs::copy(&over_manifest, bundle_dir.join("manifest.sha256")).unwrap();
    assert!(own_escalation_bundles(tmp.path()).unwrap().is_empty());
}

#[test]
fn format_limit_and_hash_reader_cover_byte_limits_and_read_errors() {
    assert_eq!(MAX_MANIFEST, 65_536);
    assert_eq!(MAX_BUNDLE_FILE, 20_971_520);
    assert_eq!(format_limit(0), "0 bytes");
    assert_eq!(format_limit(500), "500 bytes");
    assert_eq!(format_limit(2048), "2 KiB");
    assert_eq!(format_limit(2 * 1024 * 1024), "2 MiB");

    struct ScriptedRead(Vec<io::Result<&'static [u8]>>);
    impl Read for ScriptedRead {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.remove(0) {
                Ok(chunk) => {
                    buf[..chunk.len()].copy_from_slice(chunk);
                    Ok(chunk.len())
                }
                Err(e) => Err(e),
            }
        }
    }

    let path = Path::new("sample.bin");
    let mut interrupted = ScriptedRead(vec![
        Err(io::Error::new(io::ErrorKind::Interrupted, "retry")),
        Ok(b"hi"),
        Ok(b""),
    ]);
    assert_eq!(
        hash_reader(&mut interrupted, path, 10).unwrap(),
        sha256(b"hi")
    );

    let mut denied = ScriptedRead(vec![Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        "denied",
    ))]);
    assert_eq!(
        hash_reader(&mut denied, path, 10).unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );

    let mut exact = ScriptedRead(vec![Ok(b"abcd"), Ok(b"")]);
    assert_eq!(hash_reader(&mut exact, path, 4).unwrap(), sha256(b"abcd"));

    let mut over = ScriptedRead(vec![Ok(b"abcd")]);
    let err = hash_reader(&mut over, path, 3).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert!(
        err.to_string().contains("exceeds the 3 bytes limit"),
        "{err}"
    );
}
