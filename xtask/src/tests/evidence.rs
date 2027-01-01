// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Check fixture responses and the resulting maintenance report.

use super::*;

#[test]
fn an_incomplete_response_cannot_confirm_evidence_a_domain_or_a_law() {
    let agent = loopback_agent();
    let (url, requests) = serve_response(
        "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"Status\":0}".into(),
        3,
    );
    assert!(matches!(
        evidence_page(&agent, &url),
        Err(PageError::Failed(_))
    ));
    let dns = dns_query(&agent, &url, "example", "MX").unwrap_err();
    let version = latest_version(&agent, &url, "TEST-TITLE").unwrap_err();
    assert_eq!(dns, version);
    assert_eq!(requests.try_iter().count(), 3);
}

#[test]
fn evidence_clients_parse_responses_and_propagate_http_errors() {
    let agent = loopback_agent();
    let (latest, latest_requests) = serve_replies(
        "200 OK",
        "application/json",
        r#"{"value":[{"registerId":"TEST-VERSION"}]}"#,
        1,
    );
    assert_eq!(
        latest_version(&agent, &latest, "TEST-TITLE"),
        Ok("TEST-VERSION".to_owned())
    );
    assert_eq!(
        latest_requests
            .try_iter()
            .map(decode_request)
            .collect::<Vec<_>>(),
        [version_request("TEST-TITLE")]
    );
    let latest_unavailable = serve_once("503 Service Unavailable");
    assert!(
        latest_version(&agent, &latest_unavailable, "TEST-TITLE")
            .unwrap_err()
            .contains("503")
    );
    let (dns, dns_requests) = serve_replies(
        "200 OK",
        "application/json",
        r#"{"Status":0,"Answer":[{"type":15,"data":"10 mx.example."}]}"#,
        1,
    );
    assert_eq!(
        dns_query(&agent, &dns, "example", "MX"),
        Ok(records(&["10 mx.example."]))
    );
    assert_eq!(
        dns_requests.try_iter().collect::<Vec<_>>(),
        ["GET /?name=example&type=MX HTTP/1.1"]
    );
    let dns_unavailable = serve_once("503 Service Unavailable");
    assert!(
        dns_query(&agent, &dns_unavailable, "example", "MX")
            .unwrap_err()
            .contains("503")
    );
}

fn register_fixture(entry_path: &std::path::Path) -> [Receiver<String>; 2] {
    let (form, form_requests) = serve_replies("200 OK", "text/plain", "", 1);
    // The entry's source page is searched for its email address, so it is served here
    // too: the test must not reach the internet.
    let filler = "Privacy policy text. ".repeat(30);
    let (source, source_requests) = serve_replies(
        "200 OK",
        "text/html",
        &format!("<html><body><main>{filler} privacy@example.com.au</main></body></html>"),
        1,
    );
    let entry = ENTRY
        .replace("https://example.com.au/form", &form)
        .replace("https://example.com.au/privacy", &source);
    std::fs::write(entry_path, entry).unwrap();
    [form_requests, source_requests]
}

#[test]
fn drift_loads_a_register_and_reports_success_using_local_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let fixture = temp.path();
    let entry_path = fixture.join("example-au.toml");
    let [form_requests, source_requests] = register_fixture(&entry_path);
    let (dns, dns_requests) = serve_replies(
        "200 OK",
        "application/json",
        r#"{"Status":0,"Answer":[{"type":15,"data":"10 mx.example."}]}"#,
        1,
    );
    let (versions, version_requests) = serve_replies(
        "200 OK",
        "application/json",
        r#"{"value":[{"registerId":"TEST-VERSION"}]}"#,
        LAWS.len(),
    );
    let status = drift(
        fixture,
        None,
        &loopback_agent(),
        &loopback_agent(),
        &dns,
        &versions,
        &[],
    );
    std::fs::remove_file(&entry_path).unwrap();
    std::fs::remove_dir(fixture).unwrap();
    assert_eq!(status, ExitCode::SUCCESS);
    for requests in [form_requests, source_requests] {
        assert_eq!(requests.try_iter().collect::<Vec<_>>(), ["GET / HTTP/1.1"]);
    }
    assert_eq!(
        dns_requests.try_iter().collect::<Vec<_>>(),
        ["GET /?name=example.com.au&type=MX HTTP/1.1"]
    );
    assert_eq!(
        version_requests
            .try_iter()
            .map(decode_request)
            .collect::<Vec<_>>(),
        LAWS.map(|(_, title, _)| version_request(title))
    );
}

fn drift_entries(
    changed: &str,
    form: &str,
    refused: &str,
    dead: &str,
    unchanged: &str,
) -> [SourceFile; 3] {
    let mut entry = ENTRY
        .replace("https://example.com.au/privacy", changed)
        .replace("https://example.com.au/form", form);
    let other = "0".repeat(64);
    for (url, digest) in [
        (changed, &other),
        (refused, &other),
        (dead, &other),
        (unchanged, &sha256(b"fixture")),
    ] {
        entry.push_str(&format!(
            "\n[[evidence]]\nurl = \"{url}\"\nchecked_at = 2026-10-30\nsha256 = \"{digest}\"\n",
        ));
    }
    let malformed = SourceFile {
        name: "malformed.toml".to_owned(),
        text: "not = ".to_owned(),
    };
    let retired = source(&format!(
        "{}\n[obsolete]\nreason = \"closed\"\n\n[[evidence]]\n\
         url = \"https://retired.invalid/\"\nchecked_at = 2026-10-30\nsha256 = \"0\"\n",
        ENTRY
            .replace("example-au", "retired-au")
            .replace("example.com.au", "retired.invalid")
    ));
    [source(&entry), retired, malformed]
}

fn check_saved_pages(text_dir: &std::path::Path, changed: &str, legal: &str) {
    let saved: Vec<_> = std::fs::read_dir(text_dir)
        .unwrap()
        .map(|item| {
            let path = item.unwrap().path();
            let text = std::fs::read_to_string(&path);
            std::fs::remove_file(path).unwrap();
            text.unwrap()
        })
        .collect();
    std::fs::remove_dir(text_dir).unwrap();
    assert_eq!(saved.len(), 2);
    for (url, excerpt) in [
        (changed, "Email privacy@example.com.au."),
        (legal, "New fixture policy."),
    ] {
        assert!(
            saved
                .iter()
                .any(|text| { text.starts_with(&format!("{url}\n\n")) && text.contains(excerpt) })
        );
    }
}

#[test]
fn drift_report_separates_changed_evidence_failed_checks_and_laws() {
    let changed = serve_html("Email privacy@example.com.au.");
    let refused = serve_once("403 Forbidden");
    let dead = serve_once("404 Not Found");
    let form = serve_once("404 Not Found");
    let legal = serve_html("New fixture policy.");
    let unchanged = serve_body("200 OK", "application/pdf", "fixture");
    let entries = drift_entries(&changed, &form, &refused, &dead, &unchanged);
    let lookup = |domain: &str, record: &str| {
        assert_eq!((domain, record), ("example.com.au", "MX"));
        Ok(Dns::NoSuchName)
    };
    let latest = |_: &str| Ok("TEST-VERSION".to_owned());
    let temp = tempfile::tempdir().unwrap();
    let text_dir = temp.path();
    let report = drift_report(
        &loopback_agent(),
        &entries,
        Some(text_dir),
        &lookup,
        &latest,
        &[stale_page(&legal)],
    );
    check_saved_pages(text_dir, &changed, &legal);
    let sections: BTreeMap<_, _> = report
        .split("\n## ")
        .skip(1)
        .map(|section| section.split_once('\n').unwrap())
        .collect();
    assert!(sections["Changed"].contains(&format!("- `example-au`: {changed}")));
    assert!(sections["Failing"].contains(&format!("- `example-au`: {dead}: ")));
    assert!(sections["Failing"].contains("- `malformed.toml`: does not parse:"));
    assert!(!report.contains(&refused));
    assert!(!report.contains(&unchanged));
    assert!(!report.contains("retired-au"));
    assert!(sections["Channels"].contains("email domain example.com.au: domain does not exist"));
    assert!(sections["Channels"].contains(&format!("web form or manual-check page {form}: ")));
    assert!(sections["Laws"].contains("TEST-VERSION is now the latest version"));
    assert!(sections["Laws"].contains(&format!("{legal} has changed")));
}

#[test]
fn saving_text_leaves_an_existing_non_directory_alone() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("save-text");
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .unwrap()
        .write_all(b"keep")
        .unwrap();
    save_text(
        &path,
        "example-au",
        "https://example.invalid/",
        "Test page.",
    );
    let original = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(original, b"keep");
}
