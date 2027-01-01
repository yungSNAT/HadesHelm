// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Publish and replace recorded drafts.

use super::*;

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

fn letters_for_run(register: &Register) -> [Drafted<'_>; RUN.len()] {
    RUN.map(|(id, tag)| Drafted {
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
    })
}

#[test]
fn a_failed_redraft_keeps_the_earlier_letter() {
    let register = built_in_register().unwrap();
    let [mut letter, ..] = letters_for_run(&register);
    let mut state = unfinished_run();
    letter.replaces = Some(letter.tag.clone());
    let dir = tempfile::tempdir().unwrap();
    let drafts = dir.path().join("drafts");
    // The temporary name fits. Adding the backup timestamp would exceed 255 bytes.
    let name = format!("{}-{}.eml", "a".repeat(222), letter.tag);
    let path = io::drafts::write(&drafts, &name, "earlier").unwrap();
    state.messages[0].draft = Some(DraftFile {
        folder: drafts.to_str().unwrap().to_owned(),
        name,
    });
    let stage = || {
        stage_earlier_drafts(&state, std::slice::from_ref(&letter))
            .err()
            .unwrap()
    };
    assert!(stage().contains("could not set aside the earlier draft under HH-ABCDE"));
    std::fs::write(drafts.join(".ghostsoap-drafts"), "").unwrap();
    assert!(stage().contains("both draft manifests"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "earlier");
}

/// Publish `RUN`'s letters with a handover that fails on the `fails`th (none for 0), and
/// return the result and the tags handed over.
fn publish_failing(
    state: &mut State,
    fails: usize,
    copy: bool,
) -> (Result<(), String>, Vec<String>) {
    let register = built_in_register().unwrap();
    let letters = letters_for_run(&register);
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
