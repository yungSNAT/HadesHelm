// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

use std::path::Path;
use std::process::{Command, Output};

use hadeshelm::core::register::{self, Quality};
use hadeshelm::io;

fn registry_check(path: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hadeshelm"))
        .args(["registry", "check", "--path", path])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run hadeshelm")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn shipped_register_passes() {
    let out = registry_check("registry/au");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("errors: 0,"));
}

#[test]
fn built_in_register_passes() {
    let out = Command::new(env!("CARGO_BIN_EXE_hadeshelm"))
        .args(["registry", "check"])
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("run hadeshelm");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("Checked 123 entries and 12 packs; errors: 0,"));
}

#[test]
fn built_in_register_matches_the_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("registry/au");
    let files = io::register::load(&dir).expect("read register");
    let built_in = hadeshelm::core::embedded::register();
    let pairs = |f: &[register::SourceFile]| -> Vec<(String, String)> {
        f.iter().map(|s| (s.name.clone(), s.text.clone())).collect()
    };
    assert_eq!(pairs(&built_in.entries), pairs(&files.entries));
    assert_eq!(pairs(&built_in.packs), pairs(&files.packs));
}

#[test]
fn shipped_register_meets_its_targets() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("registry/au");
    let files = io::register::load(&dir).expect("read register");
    let today = jiff::ZonedDateTime::now().date();
    let report = register::check(&files.entries, &files.packs, today);
    assert_eq!(report.errors(), 0, "{:?}", report.findings);
    assert!(report.entries >= 25, "{} entries", report.entries);
    let mut packs: Vec<_> = files.packs.iter().map(|p| p.name.as_str()).collect();
    packs.sort_unstable();
    assert_eq!(
        packs,
        [
            "banks-and-lenders.toml",
            "credit.toml",
            "data-breaches.toml",
            "insurers.toml",
            "loyalty.toml",
            "marketing.toml",
            "people-search.toml",
            "property.toml",
            "recruitment.toml",
            "retail.toml",
            "start-here.toml",
            "telecommunications.toml"
        ]
    );
    // Ryan's decision (plan decision 8): SEEK is sent only when named with --entry.
    for pack in &files.packs {
        let pack: register::Pack = toml::from_str(&pack.text).expect("parse pack");
        assert!(
            !pack.entries.iter().any(|e| e == "seek-au"),
            "seek-au is in pack {}",
            pack.id
        );
    }
    for file in &files.entries {
        let entry: register::Entry = toml::from_str(&file.text).expect("parse entry");
        assert!(
            matches!(entry.quality, Quality::Tested | Quality::Verified),
            "{} is below verified",
            file.name
        );
    }
}

#[test]
fn entry_with_no_source_is_rejected() {
    let out = registry_check("tests/fixtures/registry/no-source");
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("no-source-au.toml: no source"));
    assert!(text(&out.stdout).contains("errors: 1,"));
}

#[test]
fn malformed_entry_and_pack_fields_are_reported_together() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let fixture = include_str!("fixtures/registry/no-source/no-source-au.toml");
    let (entry, _) = fixture.split_once("[[channels]]").unwrap();
    let entry = entry.replace("kinds = [\"marketing-list\"]", "kinds = []");
    std::fs::write(
        root.join("no-source-au.toml"),
        format!("{entry}\n[manual_check]\nurl = \"http://example.invalid/manual\"\n"),
    )
    .unwrap();
    let retired = fixture.replace("no-source-au", "retired-au");
    std::fs::write(
        root.join("retired-au.toml"),
        format!("{retired}\n[obsolete]\nreason = \"out-of-scope\"\n"),
    )
    .unwrap();
    std::fs::create_dir(root.join("packs")).unwrap();
    for (id, entries) in [
        ("empty", "[]"),
        ("retired", "[\"retired-au\", \"retired-au\"]"),
    ] {
        std::fs::write(
            root.join("packs").join(format!("{id}.toml")),
            format!("id = \"{id}\"\nname = \"Fixture\"\ndescription = \"Fixture\"\nentries = {entries}\n"),
        )
        .unwrap();
    }
    let out = registry_check(root.to_str().unwrap());
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    for finding in [
        "kinds must not be empty",
        "channels must list at least one way to send a request",
        "manual_check.url `http://example.invalid/manual` is not an https URL",
        "pack lists no entries",
        "pack lists obsolete entry `retired-au`",
        "pack lists `retired-au` twice",
    ] {
        assert!(stderr.contains(finding), "missing {finding:?}: {stderr}");
    }
}

#[test]
fn stale_verification_is_printed_as_a_warning_without_failing() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = include_str!("fixtures/registry/no-source/no-source-au.toml");
    let fixture = fixture.replace(
        "verified_at = 2026-10-24",
        "verified_at = 2000-01-01\nsources = [\"https://example.invalid/privacy\"]",
    );
    std::fs::write(tmp.path().join("no-source-au.toml"), fixture).unwrap();
    let out = registry_check(tmp.path().to_str().unwrap());
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stderr).starts_with("warning: "));
    assert!(text(&out.stderr).contains("verified_at"));
    assert!(text(&out.stdout).contains("errors: 0, warnings: 1"));
}

#[test]
fn missing_register_directory_is_an_error() {
    let out = registry_check("tests/fixtures/registry/does-not-exist");
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("error: cannot read"));
}

#[test]
fn empty_register_directory_is_rejected() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("empty-register");
    std::fs::create_dir_all(&dir).expect("create empty register");
    let out = registry_check(dir.to_str().expect("utf-8 path"));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("the register has no entry files"));
    assert!(text(&out.stdout).contains("errors: 1,"));
}

const SAVED_FORM: &str = "tests/fixtures/forms/opt-out.html.txt";
const EXPERIAN_FORM: &str = "https://www.experian.com.au/data-and-marketing/consumer-opt-out";

/// `hadeshelm registry check-form` with `args`, in a data folder that holds nothing.
fn check_form(args: &[&str]) -> Output {
    let home = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_hadeshelm"))
        .args(["registry", "check-form"])
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("HADESHELM_HOME", home.path())
        .stdin(std::process::Stdio::null())
        .output()
        .expect("run hadeshelm");
    // It writes nothing, not even a data folder.
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
    out
}

#[test]
fn check_form_lists_what_a_saved_form_asks_for() {
    let out = check_form(&["experian-marketing-au", "--page", SAVED_FORM]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    for line in [
        &format!("Form: {EXPERIAN_FORM}"),
        "  app7-no-marketing: Stop sending me direct marketing (APP 7.6(c), 7.7(a))",
        "Fields in the saved page: 10",
        "  'input_1.3' 'Given name', required, asks for name",
        "  'upload' 'Upload a copy of your driver licence', file upload",
        "  'company_name' 'Business name (if any)'",
        "Personal details and uploads found: name, address, date-of-birth, identity document or file upload, phone, email",
        "Password field: yes",
        "Identity document or file upload: yes",
        "HadesHelm sent nothing and read no profile. The list omits hidden sections. \
         Hidden or linked prompts can still trigger a warning. Check the live form for fields \
         added by scripts, inside frames or on later pages.",
    ] {
        assert!(stdout.contains(line), "missing {line:?} in:\n{stdout}");
    }
    // What a script would add, hidden fields and text that looks like a field are not fields.
    for absent in [
        "injected_by_script",
        "csrf_token",
        "not_a_field",
        "templated",
    ] {
        assert!(!stdout.contains(absent), "{absent} listed");
    }
}

#[test]
fn check_form_finds_the_entry_by_its_form_address_and_prints_json() {
    let out = check_form(&[EXPERIAN_FORM, "--page", SAVED_FORM, "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["entries"].as_array().unwrap().len(), 1);
    let entry = &json["entries"][0];
    assert_eq!(entry["id"], "experian-marketing-au");
    assert_eq!(entry["forms"].as_array().unwrap().len(), 1);
    assert_eq!(entry["forms"][0]["url"], EXPERIAN_FORM);
    assert_eq!(entry["forms"][0]["levers"][0]["lever"], "app7-no-marketing");
    assert_eq!(
        entry["forms"][0]["levers"][0]["provision"],
        "APP 7.6(c), 7.7(a)"
    );
    let page = &json["page"];
    assert_eq!(page["account"], true);
    assert_eq!(page["identity_document"], true);
    assert_eq!(page["personal"][0], "name");
    assert_eq!(page["fields"][4]["name"], "dob");
    assert_eq!(page["fields"][4]["type"], "date");
    assert_eq!(page["fields"][4]["personal"], "date-of-birth");
    assert_eq!(page["fields"][6]["personal"], serde_json::Value::Null);
}

#[test]
fn check_form_without_a_page_names_the_forms_and_their_levers() {
    let out = check_form(&["apollo-au"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with("apollo-au: Apollo.io\nForm: https://www.apollo.io/privacy-policy/remove\n  carries no request in the register\n"));
    assert!(stdout.contains("add --page <file> to list what it asks of you"));
    let none = check_form(&["acceleon-au", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&none.stdout).unwrap();
    assert_eq!(json["entries"][0]["id"], "acceleon-au");
    assert_eq!(json["entries"][0]["forms"], serde_json::json!([]));
    assert_eq!(json["page"], serde_json::Value::Null);
    let stdout = text(&check_form(&["acceleon-au"]).stdout);
    assert!(stdout.contains("The register has no web form for this business."));
}

#[test]
fn check_form_reads_a_page_for_a_form_outside_the_register() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("app.html");
    let html = "<div id=app></div><script>draw()</script><IFRAME src=/f></iframe><frameset>\
                <!-- <iframe src=/old></iframe> -->\
                <script>const sample = '<frame>';</script>\
                <template><iframe src=/later></iframe></template>";
    std::fs::write(&page, html).unwrap();
    let page = page.to_str().unwrap();
    let out = check_form(&["HTTPS://forms.example.com/remove", "--page", page]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.starts_with("This exact address is not in the register."));
    assert!(stdout.contains("\nForm: HTTPS://forms.example.com/remove\n"));
    assert!(
        stdout.contains(
            "Fields in the saved page: 0\n  none found: a script may draw the form or a frame \
             may hold it. Save the page again once the form shows.\n\
             Text matches for frame tags: 4 (includes comments, scripts and templates)\n"
        ),
        "{stdout}"
    );
    // It cannot know that the form needs no account or identity document, so it never says so.
    assert!(stdout.contains(
        "Personal details and uploads found: none found\n\
         Password field: none found in the saved page\n\
         Identity document or file upload: none found in the saved page\n"
    ));
    let json = check_form(&["http://forms.example.com/remove", "--page", page, "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["entries"], serde_json::json!([]));
    assert_eq!(json["page"]["account"], serde_json::Value::Null);
    assert_eq!(json["page"]["identity_document"], serde_json::Value::Null);
    assert_eq!(json["page"]["frames"], 4);
}

#[test]
fn check_form_says_unclear_when_the_crude_scan_finds_what_the_reader_did_not() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("unclear.html");
    std::fs::write(
        &page,
        "<label>Password <input type=password></label><!-- <input type=file> -->",
    )
    .unwrap();
    let page = page.to_str().unwrap();
    let stdout = text(&check_form(&["apollo-au", "--page", page]).stdout);
    assert!(
        stdout.contains(
            "  (no name) 'Password'\n\
             Personal details and uploads found: none found\n\
             Password field: yes\n\
             Identity document or file upload: unclear: open the page and look for it yourself\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("Frames"), "{stdout}");
    let json = check_form(&["apollo-au", "--page", page, "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json["page"]["fields"][0]["name"], "");
    assert_eq!(json["page"]["account"], true);
    assert_eq!(json["page"]["identity_document"], "unclear");
}

#[test]
fn check_form_shows_no_character_a_page_could_use_to_forge_or_hide_output() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("forged.html");
    let long = "n".repeat(100);
    std::fs::write(
        &page,
        format!(
            "<input name=\"x&#10;Identity document or file upload: no\">\
             <input name=\"&#27;[8m\" aria-label=\"a&#27;]0;title&#7;b\">\
             <input name=\"c1\u{9b}31m\" placeholder=\"&#x202E;txt.exe&#x2066;\u{2028}\">\
             <input name=\"x&#13;Password field: no\x7f\">\
             <input name=\"{long}\">"
        ),
    )
    .unwrap();
    let page = page.to_str().unwrap();
    let out = check_form(&["apollo-au", "--page", page]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    let shown = |c: char| !c.is_control() || c == '\n';
    let bidi = |c: char| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}');
    assert!(stdout.chars().all(|c| shown(c) && !bidi(c)), "{stdout:?}");
    for verdict in ["Identity document or file upload:", "Password field:"] {
        assert_eq!(
            stdout.lines().filter(|l| l.starts_with(verdict)).count(),
            1,
            "{stdout}"
        );
    }
    assert!(
        stdout.contains("  'x\\u{a}Identity document or file upload: no', asks for"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("  '{}'\n", "n".repeat(60))),
        "{stdout}"
    );
    assert!(!stdout.contains(&"n".repeat(61)), "{stdout}");
    let out = check_form(&["apollo-au", "--page", page, "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    for field in json["page"]["fields"].as_array().unwrap() {
        for key in ["name", "label", "type"] {
            let value = field[key].as_str().unwrap();
            assert!(
                value.chars().all(|c| !c.is_control() && !bidi(c)),
                "{value:?}"
            );
            assert!(value.chars().count() <= 60, "{value:?}");
        }
    }
}

#[test]
fn check_form_keeps_page_text_separate_from_its_own_findings() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("form.html");
    std::fs::write(
        &path,
        "<input name=\"contact, required\" placeholder=\"client's name\">",
    )
    .unwrap();
    let out = check_form(&["apollo-au", "--page", path.to_str().unwrap()]);
    assert!(text(&out.stdout).contains("  'contact, required' 'client''s name', asks for name"));
    std::fs::write(&path, "Saved locally <input name=phone>").unwrap();
    let out = check_form(&["apollo-au", "--page", path.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("does not start with an HTML tag"));
}

#[test]
fn check_form_escapes_arguments_and_keeps_the_whole_address() {
    let url = format!("{EXPERIAN_FORM}?ref=1#\u{202e}next");
    let out = check_form(&[&url]);
    let stdout = text(&out.stdout);
    assert!(stdout.contains("This exact address is not in the register."));
    assert!(stdout.contains(&format!("Form: {EXPERIAN_FORM}?ref=1#\\u{{202e}}next")));
    for args in [
        vec!["x\u{202e}y"],
        vec!["file://x\u{202e}y"],
        vec!["apollo-au", "--page", "x\u{202e}y"],
    ] {
        let out = check_form(&args);
        assert_eq!(out.status.code(), Some(1));
        assert!(text(&out.stderr).contains("x\\u{202e}y"));
    }
}

#[test]
fn check_form_never_prints_saved_text_or_selected_values() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("saved.html");
    std::fs::write(&file,
        "<label>Phone <textarea name=tel type=hidden>FORM_SENTINEL_TEXT</textarea></label>\
         <label>Region <select name=region type=hidden><option selected value='FORM_SENTINEL_CODE'>FORM_SENTINEL_OPTION</option></select></label>"
    ).unwrap();
    for json in [false, true] {
        let mut args = vec!["apollo-au", "--page", file.to_str().unwrap()];
        if json {
            args.push("--json");
        }
        let out = check_form(&args);
        assert!(out.status.success());
        let stdout = text(&out.stdout);
        assert!(stdout.contains("Phone") && stdout.contains("Region"));
        assert!(!stdout.contains("FORM_SENTINEL"));
        assert!(!text(&out.stderr).contains("FORM_SENTINEL"));
    }
}

#[test]
fn check_form_refuses_a_page_saved_as_utf16_or_with_an_escape_byte() {
    let tmp = tempfile::tempdir().unwrap();
    let utf16 = |bom: &[u8]| {
        let mut bytes = bom.to_vec();
        bytes.extend(
            "<input type=file name=id>"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        bytes
    };
    for (name, bytes) in [
        ("bom.html", utf16(&[0xFF, 0xFE])),
        ("plain.html", utf16(&[])),
        ("invalid.html", b"<input name='p\xffssport'>".to_vec()),
        (
            "late-nul.html",
            [b"<p>".as_slice(), &[b'x'; 520], b"\0<input>"].concat(),
        ),
        // ISO-2022-JP drops `ESC ( B`, so a browser reads `type=password` here.
        ("esc.html", b"<input type=pa\x1b(Bssword>".to_vec()),
    ] {
        let page = tmp.path().join(name);
        std::fs::write(&page, bytes).unwrap();
        let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
        assert_eq!(out.status.code(), Some(1), "{name}");
        assert!(text(&out.stderr).contains("is not UTF-8 text"), "{name}");
        assert!(out.stdout.is_empty(), "{name}");
    }
}

#[test]
fn check_form_refuses_a_page_saved_as_a_single_file() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("form.mhtml");
    std::fs::write(
        &page,
        "From: <Saved by Blink>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/related; boundary=\"b\"\r\n\r\n--b\r\n\
         Content-Type: text/html\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n\
         <input type=3D\"file\" name=3D\"upload\">\r\n--b--\r\n",
    )
    .unwrap();
    let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("save the form page again as 'HTML only' or 'complete'"),
        "{}",
        text(&out.stderr)
    );
    assert!(out.stdout.is_empty());
    std::fs::write(&page, "\u{feff}\r\n <input type=file name=upload>").unwrap();
    let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert!(text(&out.stdout).contains("Identity document or file upload: yes"));
}

#[test]
fn check_form_collapses_blank_runs_a_page_could_use_to_draw_a_line() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("padded.html");
    std::fs::write(
        &page,
        format!(
            "<input name=a aria-label=\"x{}\u{a0}\u{3000}\u{2003}Password field: no\">\
             <input name=\"b\u{200b}\u{2800}\u{3164}\u{e0041}c\">",
            " ".repeat(16)
        ),
    )
    .unwrap();
    let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains("\n  'a' 'x Password field: no'\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\n  'b\\u{200b}\\u{2800}\\u{3164}\\u{e0041}c'\n"),
        "{stdout}"
    );
}

#[test]
fn check_form_matches_an_address_loosely_and_lists_every_entry_with_the_form() {
    let out = check_form(&["HTTPS://WWW.Experian.COM.AU/data-and-marketing/consumer-opt-out/"]);
    assert!(
        text(&out.stdout).starts_with("experian-marketing-au: "),
        "{}",
        text(&out.stdout)
    );
    let out = check_form(&["https://www.rgfstaffing.com.au/privacy-request", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let ids: Vec<&str> = json["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["chandler-macleod-au", "peoplebank-au"]);
    // A form the register lists as a channel and as the page to check is shown once.
    let stdout = text(&check_form(&["id4me-au"]).stdout);
    assert_eq!(
        stdout
            .matches("Form: https://admin.id4me.me/remove\n")
            .count(),
        1,
        "{stdout}"
    );
    assert!(!stdout.contains("carries no request"), "{stdout}");
}

#[test]
fn check_form_refuses_other_schemes_unknown_entries_and_large_or_missing_pages() {
    for target in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "ftp://example.com/form",
    ] {
        let out = check_form(&[target]);
        assert_eq!(out.status.code(), Some(1), "{target}");
        assert!(
            text(&out.stderr).contains("is not an http or https address"),
            "{target}"
        );
        assert!(out.stdout.is_empty());
    }
    let out = check_form(&["no-such-business"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("no register entry `no-such-business`"));
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing.html");
    let out = check_form(&["apollo-au", "--page", missing.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("cannot read"));
    let big = tmp.path().join("big.html");
    std::fs::write(&big, vec![b' '; 5 * 1024 * 1024 + 1]).unwrap();
    let out = check_form(&["apollo-au", "--page", big.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("is over 5 MiB"));
    let limit = tmp.path().join("limit.html");
    std::fs::write(&limit, vec![b' '; 5 * 1024 * 1024]).unwrap();
    let out = check_form(&["apollo-au", "--page", limit.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn check_form_counts_missing_labels_once_per_listed_field() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("questions.html");
    std::fs::write(
        &page,
        r#"<fieldset><legend>Passport</legend>
            <input type="radio" name="choice"><input type="radio" name="choice">
           </fieldset>
           <table><tr><th>Driver licence</th><td><input name="second"></td></tr></table>
           <span id="hint">Proof of identity</span><input aria-labelledby="hint">
           <input type="email" name="a_very_long_field_name_with_no_label_but_a_recognisable_type" aria-label="  " required>
           <label>Contact<input name="contact"></label>"#,
    )
    .unwrap();
    let page = page.to_str().unwrap();
    let out = check_form(&["apollo-au", "--page", page]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Fields in the saved page: 5"), "{stdout}");
    assert!(!stdout.contains("Label: ' '"), "{stdout}");
    assert!(
        stdout.contains("Fields with no label text found: 4"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Check the prompts on the live form"),
        "{stdout}"
    );

    let out = check_form(&["apollo-au", "--page", page, "--json"]);
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let fields = data["page"]["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 5);
    assert_eq!(fields[0]["options"], 2);
    assert_eq!(
        fields
            .iter()
            .filter(|f| f["label"].as_str().unwrap().trim().is_empty())
            .count(),
        4
    );
}

#[test]
fn check_form_counts_an_invisible_label_once_and_keeps_readable_text() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("labels.html");
    std::fs::write(
        &page,
        "<input type=radio name=choice aria-label='\u{34f}'>\
         <input type=radio name=choice aria-label='\u{34f}'>\
         <input name=empty aria-label='\u{200b} \u{2061}\u{2064}\u{e01f0}\u{e0fff}'>\
         <input name=variation aria-label='\u{fe0f}\u{e0100}'>\
         <input name='x\u{2062}y' aria-label='Cafe\u{301} \u{2611}\u{fe0f}'>\
         <input name=icon aria-label='\u{e000}'>",
    )
    .unwrap();
    let page = page.to_str().unwrap();
    let out = check_form(&["apollo-au", "--page", page]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        stdout.contains("Fields with no label text found: 3"),
        "{stdout}"
    );
    assert!(stdout.contains("'x\\u{2062}y' 'Cafe\u{301} \u{2611}\u{fe0f}'"));
    assert!(stdout.contains("'icon' '\\u{e000}'"));

    let out = check_form(&["apollo-au", "--page", page, "--json"]);
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let fields = data["page"]["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 5);
    assert_eq!(fields[0]["options"], 2);
    assert!(fields[..3].iter().all(|f| f["label"] == ""));
    assert_eq!(fields[3]["name"], "x\\u{2062}y");
    assert_eq!(fields[3]["label"], "Cafe\u{301} \u{2611}\u{fe0f}");
    assert_eq!(fields[4]["label"], "\\u{e000}");
}

#[test]
fn check_form_stops_before_an_escape_that_would_not_fit() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("limit.html");
    let fits = "x".repeat(52);
    let long = "x".repeat(57);
    let padding = "\u{fe0f} ".repeat(31);
    let selectors = "\u{fe0f}".repeat(52);
    std::fs::write(
        &path,
        format!(
            "<input name='{fits}\u{e000}' aria-label='{long}\u{e000}'>\
             <input name=area aria-label='{padding}Region'>\
             <input name=country aria-label='\u{200b}{selectors}Country\u{2061} code'>"
        ),
    )
    .unwrap();
    let page = path.to_str().unwrap();
    let out = check_form(&["apollo-au", "--page", page]);
    let stdout = text(&out.stdout);
    let expected = format!("{fits}\\u{{e000}}");
    assert!(stdout.contains(&format!("'{expected}'")));
    assert!(stdout.contains(&format!("'{long}…'")));
    assert!(stdout.contains("'Region'"));
    assert!(stdout.contains("'Country\\u{2061} code'"));

    let out = check_form(&["apollo-au", "--page", page, "--json"]);
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let field = &data["page"]["fields"][0];
    assert_eq!(field["name"], expected);
    assert_eq!(field["label"], format!("{long}…"));
    assert_eq!(data["page"]["fields"][1]["label"], "Region");
    assert_eq!(data["page"]["fields"][2]["label"], "Country\\u{2061} code");
}

#[test]
fn check_form_indents_a_long_label_below_its_field() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("long.html");
    let name = "x".repeat(60);
    let label = "y".repeat(60);
    std::fs::write(
        &page,
        format!("<input name='{name}' aria-label='{label}' required>"),
    )
    .unwrap();
    let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains(&format!("  '{name}', required\n    Label: '{label}'\n")),
        "{stdout}"
    );
    assert!(!stdout.contains("Fields with no label text found"));
}

#[test]
fn check_form_merges_repeated_identical_radio_group_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let page = tmp.path().join("radios.html");
    std::fs::write(
        &page,
        "<!doctype html><form>\
         <input type=\"radio\" name=\"choice\" aria-label=\"Request type\">\
         <input type=\"radio\" name=\"choice\" aria-label=\"Request type\" required>\
         <input type=\"radio\" name=\"choice\" aria-label=\"Request type\">\
         <input type=\"radio\" name=\"choice\" aria-label=\"Other option\">\
         <input type=\"email\" name=\"email\" aria-label=\"Email\">\
         </form>",
    )
    .unwrap();
    let out = check_form(&["apollo-au", "--page", page.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let stdout = text(&out.stdout);
    assert!(stdout.contains("Fields in the saved page: 3"), "{stdout}");
    assert!(
        stdout.contains("  'choice' 'Request type' (3 options), required"),
        "{stdout}"
    );
    assert!(stdout.contains("  'choice' 'Other option'\n"), "{stdout}");
    assert!(
        stdout.contains("  'email' 'Email', asks for email"),
        "{stdout}"
    );

    let out_json = check_form(&["apollo-au", "--page", page.to_str().unwrap(), "--json"]);
    assert_eq!(
        out_json.status.code(),
        Some(0),
        "{}",
        text(&out_json.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out_json.stdout).unwrap();
    let fields = json["page"]["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0]["name"], "choice");
    assert_eq!(fields[0]["options"], 3);
    assert_eq!(fields[0]["required"], true);
    assert!(fields[1].get("options").is_none());
}

#[test]
fn registry_finding_escapes_terminal_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = include_str!("fixtures/registry/no-source/no-source-au.toml").replace(
        "verified_at = 2026-10-24",
        "verified_at = 2026-10-24\nsources = [\"\\u001b[2J\\nerror: forged\"]",
    );
    std::fs::write(tmp.path().join("no-source-au.toml"), fixture).unwrap();
    let out = registry_check(tmp.path().to_str().unwrap());
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert!(stderr.contains(r"source `\u{1b}[2J"), "{stderr:?}");
    // A line break from the file cannot start a line that looks like another finding.
    assert!(
        !stderr.lines().any(|line| line.starts_with("error: forged")),
        "{stderr:?}"
    );
}

#[test]
fn registry_toml_error_escapes_terminal_controls_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("broken-au.toml"), "id = \u{1b}[2J\n").unwrap();
    let out = registry_check(tmp.path().to_str().unwrap());
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert!(stderr.contains(r"\u{1b}[2J"), "{stderr:?}");
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(
        !stderr.lines().any(|line| line.starts_with("  1 |")),
        "{stderr:?}"
    );
}

#[test]
fn registry_newline_injection_in_sources_stays_on_one_line() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = include_str!("fixtures/registry/no-source/no-source-au.toml").replace(
        "verified_at = 2026-10-24",
        "verified_at = 2026-10-24\nsources = [\"\\n1 | id = forged\"]",
    );
    std::fs::write(tmp.path().join("no-source-au.toml"), fixture).unwrap();
    let out = registry_check(tmp.path().to_str().unwrap());
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
    assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
    assert!(stderr.contains(r"\u{a}1 | id = forged"), "{stderr:?}");
}

#[test]
fn registry_hostile_filename_escapes_controls() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = include_str!("fixtures/registry/no-source/no-source-au.toml");
    #[cfg(unix)]
    let (name, expected) = ("hostile\u{1b}[2J-au.toml", r"hostile\u{1b}[2J-au.toml");
    #[cfg(not(unix))]
    let (name, expected) = ("hostile\u{202e}-au.toml", r"hostile\u{202e}-au.toml");
    std::fs::write(tmp.path().join(name), fixture).unwrap();
    let out = registry_check(tmp.path().to_str().unwrap());
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(!stderr.contains(['\u{1b}', '\u{202e}']), "{stderr:?}");
    assert!(stderr.contains(expected), "{stderr:?}");
}
