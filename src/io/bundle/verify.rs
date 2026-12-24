// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! TOCTOU-safe verification of HadesHelm SHA-256 manifests and plaintext export files.

use std::io;
use std::path::{Path, PathBuf};

use crate::core::audit::{self, AuditEntry, AuditSummary};
use crate::core::printable;
use crate::core::sha256;
use crate::core::tracker::{FORMAT, State};
use crate::io::bundle::{
    MAX_BUNDLE_FILE, MAX_MANIFEST, hash_regular_file, manifest_path, read_regular_file,
};
use crate::io::state;

/// Verified files in a HadesHelm SHA-256 manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestCheck {
    pub manifest: PathBuf,
    pub files: Vec<String>,
}

fn shown(path: &Path) -> String {
    printable(&path.display().to_string(), false)
}

pub(super) fn verify_manifest_entries(
    manifest: &Path,
    preloaded: Option<(&str, &[u8])>,
    file_limit: u64,
) -> Result<ManifestCheck, String> {
    let raw = read_regular_file(manifest, MAX_MANIFEST)
        .map_err(|e| format!("cannot read manifest {}: {e}", shown(manifest)))?;
    let text = String::from_utf8(raw)
        .map_err(|_| format!("manifest {} is not valid UTF-8", shown(manifest)))?;
    let entries = audit::parse_manifest(&text)?;
    let folder = manifest.parent().unwrap_or_else(|| Path::new("."));
    let mut verified = Vec::with_capacity(entries.len());
    for item in entries {
        let actual = if let Some((name, bytes)) = preloaded
            && item.name == name
        {
            sha256(bytes)
        } else {
            let target = folder.join(&item.name);
            hash_regular_file(&target, file_limit).map_err(|e| {
                format!(
                    "manifest file {} is unreadable: {e}",
                    printable(&item.name, false)
                )
            })?
        };
        if actual != item.sha256 {
            return Err(format!(
                "SHA-256 mismatch for {}: expected {}, got {actual}",
                printable(&item.name, false),
                item.sha256
            ));
        }
        verified.push(item.name);
    }
    Ok(ManifestCheck {
        manifest: manifest.to_owned(),
        files: verified,
    })
}

/// Verify every file listed in a HadesHelm SHA-256 manifest against its SHA-256 digest.
pub fn verify_manifest_file(manifest: &Path) -> Result<ManifestCheck, String> {
    verify_manifest_entries(manifest, None, MAX_BUNDLE_FILE)
}

/// Decode a HadesHelm `State` export without running `State::problems`, so a tampered
/// `audit` chain still decodes for exact chain diagnosis whilst early format-2 `days`
/// exports are accepted as `state::load` accepts them.
fn parse_export_state(export_path: &Path, text: &str) -> Result<State, String> {
    let redact = |e: toml::de::Error| redact_toml_error(export_path, text, &e);
    let table: toml::Table = toml::from_str(text).map_err(redact)?;
    state::decode_format2(table, text).map_err(redact)
}

/// Redact TOML parse errors so raw PII lines from an export never appear in stderr/logs.
fn redact_toml_error(path: &Path, text: &str, err: &toml::de::Error) -> String {
    let place = err.span().map_or_else(String::new, |span| {
        let prefix = &text[..span.start.min(text.len())];
        let line = prefix.matches('\n').count() + 1;
        let col = prefix
            .rsplit_once('\n')
            .map_or(prefix.len(), |(_, tail)| tail.len())
            + 1;
        format!(" at line {line}, column {col}")
    });
    format!(
        "export {} is not a valid HadesHelm state export{place}",
        shown(path)
    )
}

/// Outcome of verifying a plaintext export file and any companion manifest.
#[derive(Debug, Clone)]
pub struct ExportCheck {
    pub summary: AuditSummary,
    pub entries: Vec<AuditEntry>,
    pub manifest: Option<ManifestCheck>,
}

/// Verify a plaintext HadesHelm export from a single TOCTOU-safe read (no symlink
/// following), checking its schema, audit hash chain and companion `.sha256` manifest.
pub fn verify_export_file(export_path: &Path) -> Result<ExportCheck, String> {
    let raw = read_regular_file(export_path, MAX_BUNDLE_FILE)
        .map_err(|e| format!("cannot read export {}: {e}", shown(export_path)))?;
    let text = String::from_utf8(raw)
        .map_err(|_| format!("export {} is not valid UTF-8", shown(export_path)))?;
    let state = parse_export_state(export_path, &text)?;
    if state.format != FORMAT {
        return Err(format!(
            "export {} has unsupported state format {}, expected {FORMAT}",
            shown(export_path),
            state.format
        ));
    }
    let summary = audit::verify_chain(&state.audit)?;
    let expected = export_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let companion = manifest_path(export_path);
    let manifest = match std::fs::symlink_metadata(&companion) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        _ => {
            let checked = verify_manifest_entries(
                &companion,
                Some((&expected, text.as_bytes())),
                MAX_BUNDLE_FILE,
            )?;
            if !checked.files.iter().any(|name| name == &expected) {
                return Err(format!(
                    "companion manifest {} does not cover {}",
                    shown(&companion),
                    printable(&expected, false)
                ));
            }
            Some(checked)
        }
    };
    Ok(ExportCheck {
        summary,
        entries: state.audit,
        manifest,
    })
}
