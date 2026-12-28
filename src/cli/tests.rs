// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Unit tests of the command line's helpers.

use super::*;

#[test]
fn a_repeated_tag_is_retried() {
    let used = ["HH-ABCDE".to_owned()];
    let tag = unused_tag(&used, |attempt| {
        ["HH-ABCDE", "HH-FGHJK"][attempt as usize].to_owned()
    });
    assert_eq!(tag, "HH-FGHJK");
}

/// `--on` and `--agreed-until` read a calendar day as year, month and day; a month or day
/// may drop its leading zero, and nothing may follow the day.
#[test]
fn a_date_option_reads_year_month_and_day() {
    for (text, read) in [
        ("2026-11-05", "2026-11-05"),
        ("2026-1-5", "2026-01-05"),
        ("2028-02-29", "2028-02-29"),
        ("0099-11-05", "0099-11-05"),
    ] {
        assert_eq!(parse_date(text).unwrap().to_string(), read, "{text}");
    }
    for text in [
        "",
        "2026-02-29",
        "2026-11-31",
        "2026-13-01",
        "2026-11-05x",
        "2026-11-05 ",
        "2026/11/05",
        "20261105",
        "2026-11-05T00:00",
        "10000-01-01",
    ] {
        assert_eq!(
            parse_date(text).unwrap_err(),
            "use a date such as 2026-11-30",
            "{text:?}"
        );
    }
}

/// No register entry offers the Spam Act lever yet, so `status` meets its business days
/// only here.
#[test]
fn status_names_each_kind_of_deadline_and_dates_only_those_with_a_day() {
    let day = jiff::civil::date(2026, 11, 16);
    assert_eq!(due_text(Due::Statutory(day)), "  law's last day 2026-11-16");
    assert_eq!(due_text(Due::Guide(day)), "  OAIC guide 2026-11-16");
    assert!(due_text(Due::Unknown).contains("5 business days after sending"));
    assert_eq!(due_text(Due::None), "");
    assert_eq!(due_date(Due::Statutory(day)), Some(day));
    assert_eq!(due_date(Due::Unknown), None);
    assert_eq!(due_date(Due::None), None);
}

#[test]
fn named_windows_output_calls_for_a_folder_warning() {
    let mut output = Vec::new();
    warn_unchecked_out(false, true, &mut output);
    warn_unchecked_out(true, false, &mut output);
    assert!(output.is_empty());
    warn_unchecked_out(true, true, &mut output);
    let warning = String::from_utf8(output).unwrap();
    assert!(warning.contains("does not check who else can open the --out folder"));
}

#[test]
fn draft_files_match_the_written_channel_and_never_use_phone() {
    let dir = tempfile::tempdir().unwrap();
    let drafts = dir.path().join("drafts");
    let register = built_in_register().unwrap();
    let entry = &register.entries["australia-post-au"];
    let phone = Letter {
        kind: ChannelKind::Phone,
        to: "0000000000".to_owned(),
        subject: "Test letter".to_owned(),
        body: "Test body".to_owned(),
    };
    let auto_out = Output {
        format: DraftFormat::Auto,
        copy: false,
        mailto: false,
    };
    let auto_mailto = Output {
        mailto: true,
        ..auto_out
    };
    let err = write_draft(&drafts, entry, "HH-01234", &phone, None, auto_out).unwrap_err();
    assert_eq!(err, "plans never send letters by phone");
    assert!(!drafts.exists());

    for (kind, to, tag) in [
        (ChannelKind::Post, "PO Box 1", "HH-ABCDE"),
        (
            ChannelKind::WebForm,
            "https://example.invalid/form",
            "HH-FGHJK",
        ),
    ] {
        let letter = Letter {
            kind,
            to: to.to_owned(),
            subject: "Test letter".to_owned(),
            body: "Test body".to_owned(),
        };
        write_draft(&drafts, entry, tag, &letter, None, auto_mailto).unwrap();
        let path = drafts.join(format!("australia-post-au-{tag}.txt"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "Test body\n");
    }
    let email = Letter {
        kind: ChannelKind::Email,
        to: "privacy@example.invalid".to_owned(),
        ..phone
    };
    write_draft(&drafts, entry, "HH-56789", &email, None, auto_mailto).unwrap();
    assert!(drafts.join("australia-post-au-HH-56789.eml").is_file());
}

const RUN: [(&str, &str); 3] = [
    ("australia-post-au", "HH-ABCDE"),
    ("cotality-au", "HH-FGHJK"),
    ("equifax-marketing-au", "HH-MNPQR"),
];

/// A state holding `RUN`'s letters as drafted and not yet handed over.
fn unfinished_run() -> State {
    let mut state = State::new(Profile {
        full_name: "Lara Croft".to_owned(),
        ..Profile::default()
    });
    for (id, tag) in RUN {
        state.messages.push(tracker::Message {
            tag: tag.to_owned(),
            entry: id.to_owned(),
            channel: ChannelKind::Email,
            address: "privacy@example.invalid".to_owned(),
            drafted: jiff::civil::date(2026, 11, 17),
            draft: None,
            superseded: false,
            unfinished: true,
            sends: Vec::new(),
            requests: vec![tracker::Request::new(Lever::App7Source)],
        });
    }
    state
}

/// Publish `RUN`'s letters with a handover that fails on the `fails`th (none for 0), and
/// return the result and the tags handed over.
fn publish_failing(
    state: &mut State,
    fails: usize,
    copy: bool,
) -> (Result<(), String>, Vec<String>) {
    let register = built_in_register().unwrap();
    let letters = RUN.map(|(id, tag)| Drafted {
        entry: &register.entries[id],
        tag: tag.to_owned(),
        letter: Letter {
            kind: ChannelKind::Email,
            to: "privacy@example.invalid".to_owned(),
            subject: format!("Test letter {tag}"),
            body: "Test body".to_owned(),
        },
        missing: Vec::new(),
        dropped: Vec::new(),
        replaces: None,
        pdf: None,
    });
    let mut handed = Vec::new();
    let redraft = io::drafts::Redraft::default();
    let result = publish_with(letters.into(), redraft, copy, state, |letter| {
        handed.push(letter.tag.clone());
        if handed.len() == fails {
            Err(format!("cannot write {}", letter.tag))
        } else {
            Ok(())
        }
    });
    (result.map(|_| ()), handed)
}

/// A run of 3 letters whose third handover fails (R3520), as a full folder or a file in
/// the way would make it, says the letters written before it need `clean` (R1946).
#[test]
fn a_run_that_fails_part_way_keeps_its_letters_unfinished_and_asks_for_clean() {
    let unfinished = |state: &State| state.messages.iter().filter(|m| m.unfinished).count();
    let mut state = unfinished_run();
    let (failed, handed) = publish_failing(&mut state, 3, false);
    assert_eq!(handed, RUN.map(|(_, tag)| tag));
    assert_eq!(
        failed.unwrap_err(),
        "cannot write HH-MNPQR\nThe letters written before it are plaintext drafts. Once \
             you no longer need them, run `hadeshelm clean`."
    );
    assert_eq!(unfinished(&state), 3);
    // Nothing written before the failure, or nothing written at all: no reminder.
    let (failed, _) = publish_failing(&mut state, 1, false);
    assert_eq!(failed.unwrap_err(), "cannot write HH-ABCDE");
    let (failed, _) = publish_failing(&mut state, 2, true);
    assert_eq!(failed.unwrap_err(), "cannot write HH-FGHJK");
    assert_eq!(unfinished(&state), 3);
    let (done, handed) = publish_failing(&mut state, 0, false);
    assert_eq!((done, handed.len()), (Ok(()), 3));
    assert_eq!(unfinished(&state), 0);
}

#[test]
fn channel_and_deadline_labels_preserve_their_distinctions() {
    assert_eq!(ChannelKind::Phone.label(), "phone");
    assert_eq!(
        deadline_summary(Deadline::BusinessDays(5)),
        "5 business days"
    );
    assert_eq!(
        deadline_summary(Deadline::Reasonable { guide_days: None }),
        "a reasonable period"
    );
    assert_eq!(deadline_summary(Deadline::NotStated), "no time set");
}

/// `--lever` and `--channel` take the names the register writes, and list them on a mistake.
#[test]
fn lever_and_channel_names_parse_as_the_register_writes_them() {
    for lever in Lever::ALL {
        assert_eq!(parse_lever(lever.name()), Ok(lever));
    }
    let names = Lever::ALL.map(Lever::name).join(", ");
    assert_eq!(
        parse_lever("App12"),
        Err(format!("unknown lever; use one of {names}"))
    );
    for kind in [
        ChannelKind::Email,
        ChannelKind::WebForm,
        ChannelKind::Post,
        ChannelKind::Phone,
    ] {
        assert_eq!(parse_channel(&named(kind)), Ok(kind));
    }
    assert_eq!(
        parse_channel("Email"),
        Err("use email, web-form, post or phone".to_owned())
    );
}

#[test]
fn audit_command_rejects_export_and_manifest_together() {
    let args = AuditArgs {
        export: Some(PathBuf::from("a.toml")),
        manifest: Some(PathBuf::from("b.sha256")),
        list: false,
        json: false,
        passphrase_stdin: false,
    };
    let err = audit_command(&args).unwrap_err();
    assert!(err.contains("cannot be used together"), "{err}");
}

#[test]
fn pdf_applies_to_post_only() {
    let register = built_in_register().unwrap();
    let entry = &register.entries["anz-au"];
    let name = |kind| draft_name(entry, "HH-ABCDE", kind, DraftFormat::Pdf);
    assert_eq!(name(ChannelKind::Post), "anz-au-HH-ABCDE.pdf");
    assert_eq!(name(ChannelKind::Email), "anz-au-HH-ABCDE.eml");
    assert_eq!(name(ChannelKind::WebForm), "anz-au-HH-ABCDE.txt");
    let auto = draft_name(entry, "HH-ABCDE", ChannelKind::Post, DraftFormat::Auto);
    assert_eq!(auto, "anz-au-HH-ABCDE.txt");
}

/// An invented broker in the register's format, with `extra` before `exemption_risk`.
fn invented_broker(extra: &str) -> Entry {
    toml::from_str(&format!(
        r#"
id = "fernwhistle-au"
name = "Fernwhistle Lists"
legal_entity = "Fernwhistle Lists Pty Ltd"
abn = "88 000 014 675"
kinds = ["people-search"]
priority = "standard"
quality = "verified"
verified_at = 2026-12-01
sources = ["https://fernwhistle.example.com/privacy"]
levers = ["app7-no-marketing"]
identity_fields = ["full_name", "email", "date_of_birth"]
{extra}
exemption_risk = "none"
escalation = ["oaic"]
effort = "easy"
[[channels]]
kind = "web-form"
address = "https://fernwhistle.example.com/opt-out"
levers = ["app7-no-marketing"]
"#
    ))
    .expect("entry")
}

/// No current entry in the register gives only an email address for its own opt-out, so
/// this one is invented.
#[test]
fn an_overseas_entry_with_only_an_email_is_told_to_email_it() {
    let entry: Entry = toml::from_str(
        r#"
id = "thistledown-au"
name = "Thistledown People Search"
legal_entity = "Thistledown, Inc."
kinds = ["people-search"]
priority = "standard"
quality = "verified"
verified_at = 2026-12-01
sources = ["https://thistledown.example.com/privacy"]
identity_fields = ["full_name"]
exemption_risk = "overseas"
escalation = []
effort = "medium"
[[channels]]
kind = "email"
address = "optout@thistledown.example.com"
levers = []
[manual_check]
url = "https://thistledown.example.com/au"
"#,
    )
    .expect("entry");
    assert_eq!(entry.own_route(), "its own email address");
    let text = overseas_text(&entry);
    assert!(
        text.contains("then email its own opt-out address optout@thistledown.example.com (effort:"),
        "{text}"
    );
    let step = step_json(&Step::Overseas { entry: &entry });
    assert_eq!(step["forms"], json!([]));
    assert_eq!(step["emails"], json!(["optout@thistledown.example.com"]));
}

const CONDITIONAL_ID: &str = "the register says fernwhistle-au may ask for an identity \
    document, such as when it cannot match you to its records. The form may not show this \
    step.";
const ALWAYS_ID: &str = "the register says fernwhistle-au always asks for an identity \
    document before it acts on a request, even if the form shows no upload.";
const UNCONFIRMED: &str = "the register has not confirmed that fernwhistle-au's live form \
    still asks for: email, date of birth. Check what the form asks for and why before you \
    fill it in.";
/// Both kinds of warning for `invented_broker`.
const BOTH: &str =
    "identity_document = \"conditional\"\nunconfirmed_form_fields = [\"email\", \"date_of_birth\"]";
const FORM: &str = "https://fernwhistle.example.com/opt-out";

/// `invented_broker`'s web form and its lever.
fn invented_forms() -> Vec<(String, Vec<Lever>)> {
    vec![(FORM.to_owned(), vec![Lever::App7NoMarketing])]
}

/// The text `registry check-form` gives `invented_broker` before any warning.
fn invented_text() -> String {
    let law = law::law(Lever::App7NoMarketing);
    format!(
        "fernwhistle-au: Fernwhistle Lists\nForm: {FORM}\n  app7-no-marketing: {} ({})\n",
        law.title, law.provision
    )
}

/// `registry check-form --json` for `entry` without a page.
fn form_json_of(entry: &Entry) -> Value {
    form_json(&[(entry, Vec::new())], None)
}

/// An entry without the new fields, or with neither condition, warns of nothing and keeps
/// the text and JSON it had before them.
#[test]
fn check_form_adds_nothing_for_an_old_or_settled_entry() {
    let before = json!({
        "entries": [{ "id": "fernwhistle-au", "name": "Fernwhistle Lists", "forms": [] }],
        "page": null,
    });
    for extra in [
        "",
        "identity_document = \"never\"\nunconfirmed_form_fields = []",
    ] {
        let entry = invented_broker(extra);
        assert_eq!(entry_warnings(&entry), Vec::<String>::new(), "{extra}");
        assert_eq!(
            form_json_of(&entry).to_string(),
            before.to_string(),
            "{extra}"
        );
        assert_eq!(
            entry_text(&entry, &invented_forms()),
            invented_text(),
            "{extra}"
        );
    }
}

#[test]
fn check_form_warns_of_a_conditional_identity_document() {
    let entry = invented_broker("identity_document = \"conditional\"");
    assert_eq!(entry_warnings(&entry), [CONDITIONAL_ID]);
    assert_eq!(
        form_json_of(&entry)["entries"][0]["warnings"],
        json!([CONDITIONAL_ID])
    );
}

/// The register's word is enough: `always` warns without a page and without a form.
#[test]
fn check_form_warns_of_an_identity_document_always_asked_for() {
    let entry = invented_broker("identity_document = \"always\"");
    assert_eq!(entry_warnings(&entry), [ALWAYS_ID]);
    assert_eq!(
        form_json_of(&entry)["entries"][0]["warnings"],
        json!([ALWAYS_ID])
    );
}

#[test]
fn check_form_warns_that_an_entry_is_retired() {
    let mut entry = invented_broker("");
    entry.obsolete = Some(register::Obsolete {
        reason: register::ObsoleteReason::Merged,
        replaced_by: Some("other-au".to_owned()),
    });
    let warning = "fernwhistle-au is retired: obsolete (merged); use other-au instead. \
                   HadesHelm drafts no request to fernwhistle-au.";
    assert_eq!(entry_warnings(&entry), [warning]);
    assert_eq!(
        form_json_of(&entry)["entries"][0]["warnings"],
        json!([warning])
    );
    assert!(entry_text(&entry, &invented_forms()).ends_with(&format!("warning: {warning}\n")));
}

#[test]
fn check_form_lists_unconfirmed_form_fields() {
    let entry = invented_broker("unconfirmed_form_fields = [\"email\", \"date_of_birth\"]");
    assert_eq!(entry_warnings(&entry), [UNCONFIRMED]);
    assert_eq!(
        form_json_of(&entry)["entries"][0]["warnings"],
        json!([UNCONFIRMED])
    );
}

/// The text view gives an entry's forms first, then each warning on its own `warning:`
/// line.
#[test]
fn check_form_text_gives_forms_then_warnings() {
    let entry = invented_broker(BOTH);
    assert_eq!(
        entry_text(&entry, &invented_forms()),
        format!(
            "{}warning: {CONDITIONAL_ID}\nwarning: {UNCONFIRMED}\n",
            invented_text()
        )
    );
}

/// The JSON view puts `warnings` beside the entry's forms, which keep their levers.
#[test]
fn check_form_json_gives_warnings_beside_forms() {
    let entry = invented_broker("identity_document = \"always\"");
    let law = law::law(Lever::App7NoMarketing);
    let levers = json!([{
        "lever": "app7-no-marketing",
        "title": law.title,
        "provision": law.provision,
    }]);
    assert_eq!(
        form_json(&[(&entry, invented_forms())], None),
        json!({
            "entries": [{
                "id": "fernwhistle-au",
                "name": "Fernwhistle Lists",
                "forms": [{ "url": FORM, "levers": levers }],
                "warnings": [ALWAYS_ID],
            }],
            "page": null,
        })
    );
}

/// 2 entries sharing a form address keep their own warnings: only the one the register
/// warns of gets them.
#[test]
fn check_form_json_warns_only_for_the_entry_with_warnings() {
    let warned = invented_broker(BOTH);
    let mut quiet = invented_broker("");
    quiet.id = "quillmere-au".to_owned();
    quiet.name = "Quillmere Data".to_owned();
    let json = form_json(
        &[(&warned, invented_forms()), (&quiet, invented_forms())],
        None,
    );
    assert_eq!(
        json["entries"][0]["warnings"],
        json!([CONDITIONAL_ID, UNCONFIRMED])
    );
    assert_eq!(json["entries"][1]["id"], "quillmere-au");
    assert_eq!(json["entries"][1].get("warnings"), None);
    assert_eq!(json["entries"][1]["forms"], json["entries"][0]["forms"]);
}

/// The warnings come from the register entry alone: details typed into a saved page never
/// reach them, and the page's own findings stay where they were.
#[test]
fn check_form_warnings_hold_no_page_or_personal_text() {
    let entry = invented_broker(BOTH);
    let page = form::read(
        r#"<form><label for="e">Email</label><input id="e" name="email" value="quill.marsh@example.com">
        <input name="dob" type="date" value="1901-02-03"></form>"#,
    );
    let json = form_json(&[(&entry, Vec::new())], Some(&page));
    assert_eq!(
        json["entries"][0]["warnings"],
        json!([CONDITIONAL_ID, UNCONFIRMED])
    );
    assert!(json["page"]["fields"].is_array());
}

/// The text and JSON views both run with an invented broker that has both warnings.
#[test]
fn check_form_shows_an_invented_brokers_warnings() {
    let entry = invented_broker(BOTH);
    let register = Register {
        entries: [(entry.id.clone(), entry)].into(),
        packs: std::collections::BTreeMap::new(),
    };
    for json in [false, true] {
        assert_eq!(show_form(&register, "fernwhistle-au", None, json), Ok(()));
    }
}

#[test]
fn record_drafts_caches_postal_pdf_and_write_draft_reuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let drafts = dir.path().join("drafts");
    let register = built_in_register().unwrap();
    let entry = &register.entries["anz-au"];
    let channel = Channel {
        kind: ChannelKind::Post,
        address: "PO Box 1, Sydney NSW 2000".to_owned(),
        levers: vec![Lever::App7NoMarketing],
        preferred: false,
    };
    let planned = [Planned {
        entry,
        channel: &channel,
        levers: &[Lever::App7NoMarketing],
    }];
    let mut state = unfinished_run();
    let (mut drafted, _) = record_drafts(
        &mut state,
        &planned,
        None,
        Some("drafts"),
        DraftFormat::Pdf,
        Date::constant(2026, 12, 1),
    )
    .unwrap();
    // Regenerating from the letter would now produce different bytes.
    drafted[0].letter.body = "Changed after rendering.".into();
    let cached = drafted[0].pdf.as_deref().unwrap();
    assert!(cached.starts_with("%PDF-1.4\n"));
    let output = Output {
        format: DraftFormat::Pdf,
        copy: false,
        mailto: false,
    };
    write_draft(
        &drafts,
        entry,
        &drafted[0].tag,
        &drafted[0].letter,
        Some(cached),
        output,
    )
    .unwrap();
    let path = drafts.join(format!("anz-au-{}.pdf", drafted[0].tag));
    assert_eq!(std::fs::read_to_string(path).unwrap(), cached);
}
