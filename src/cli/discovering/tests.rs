// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `discover`'s matching and report, on invented mailboxes and the built-in register.

use super::*;

const SEP: &str = "From MAILER-DAEMON Mon Dec 14 09:30:00 2026\n";
const FIXTURE: &str = include_str!("../../../tests/fixtures/mbox/invented.mbox");

/// The text and JSON reports for `mbox` against the built-in register.
fn reports(mbox: &str) -> (Vec<String>, Value) {
    let register = built_in_register().unwrap();
    let tally = tally(&register, mbox.as_bytes()).unwrap();
    (tally_text(&tally), tally_json(&tally))
}

fn entry(id: &str) -> Entry {
    let mut register = built_in_register().unwrap();
    register.entries.remove(id).unwrap()
}

#[test]
fn a_sender_matches_an_entry_domain_or_a_subdomain_of_it_only() {
    for (sender, own, matches) in [
        ("coles.com.au", "coles.com.au", true),
        ("e.coles.com.au", "coles.com.au", true),
        ("a.b.coles.com.au", "coles.com.au", true),
        ("notcoles.com.au", "coles.com.au", false),
        ("com.au", "coles.com.au", false),
        ("flybuys.com.au", "help.flybuys.com.au", false),
        ("coles.com.au.example", "coles.com.au", false),
    ] {
        assert_eq!(within(sender, own), matches, "{sender} within {own}");
    }
}

/// An entry's domains come from its email addresses and page to check, without `www.`, and
/// only where a label of the host is one of its names; web forms and sources never count.
#[test]
fn an_entrys_domains_are_its_email_and_page_hosts_that_carry_its_name() {
    for (id, domains) in [
        ("seek-au", vec!["seek.com.au"]),
        ("acxiom-au", vec!["acxiom.com"]),
        ("everyday-rewards-au", vec!["woolworths.com.au"]),
        ("suncorp-au", vec!["aami.com.au", "suncorp.com.au"]),
        ("harvey-norman-au", vec!["au.harveynorman.com"]),
        ("rea-group-au", vec!["rea-group.com"]),
        ("jetstar-au", vec![]),
        ("coles-au", vec![]),
        ("chandler-macleod-au", vec![]),
    ] {
        assert_eq!(entry_domains(&entry(id)), domains, "{id}");
    }
}

/// Hosts in the register that belong to a parent company or a vendor are no entry's own
/// domain, and no 2 entries share a domain or one inside another's.
#[test]
fn no_entry_claims_a_vendor_or_parent_host_or_another_entrys_domain() {
    let register = built_in_register().unwrap();
    let owned: Vec<(&str, String)> = register
        .entries
        .values()
        .flat_map(|e| {
            entry_domains(e)
                .into_iter()
                .map(move |d| (e.id.as_str(), d))
        })
        .collect();
    for host in [
        "qantas.com.au",
        "privacyportal-eu.onetrust.com",
        "storage.pardot.com",
        "submit-irm.trustarc.com",
        "privacy-central.eu.securiti.ai",
        "costar.com",
        "dyedurham.com",
        "rgfstaffing.com.au",
    ] {
        for (id, own) in &owned {
            assert!(!within(host, own) && !within(own, host), "{host}: {id}");
        }
    }
    for (id, own) in &owned {
        for (other, theirs) in &owned {
            assert!(
                id == other || !within(own, theirs),
                "{own} ({id}), {theirs} ({other})"
            );
        }
    }
}

/// Mail from a host an entry lists but does not own, such as Jetstar's privacy address at
/// Qantas, matches no entry.
#[test]
fn mail_from_a_parent_or_vendor_host_matches_no_entry() {
    let mbox: String = ["qantas.com.au", "rgfstaffing.com.au", "storage.pardot.com"]
        .iter()
        .map(|host| format!("{SEP}From: news@{host}\n\n"))
        .collect();
    let (text, json) = reports(&mbox);
    assert_eq!(
        text[0],
        "No sender domain in these headers matches a register entry's."
    );
    assert_eq!(json["entries"], json!([]));
}

#[test]
fn the_report_lists_matched_entries_then_unrecognised_bulk_senders() {
    let (text, _) = reports(FIXTURE);
    assert_eq!(
        text[..12],
        [
            "Register entries whose own domain matches a sender domain here:",
            "entry   seek-au: SEEK (sender domain matched in 3 messages)",
            "entry   everyday-rewards-au: Woolworths Group (Woolworths, Everyday Rewards, BIG W) \
             (sender domain matched in 1 message)",
            "To see what HadesHelm would draft to them: hadeshelm plan --entry seek-au \
             --entry everyday-rewards-au",
            "Other bulk senders, matching no entry (messages with a List-Unsubscribe header):",
            "sender  news.shop.example (4 messages)",
            "sender  deals.travel.invalid (3 messages)",
            "sender  updates.club.example (2 messages)",
            "sender  e.coles.com.au (1 message)",
            "sender  qantas.com.au (1 message)",
            "sender  weekly.digest.example (1 message)",
            SENDER_NOTE,
        ]
    );
    assert_eq!(
        text[12..],
        [
            "Read 20 messages; no readable sender domain: 1; headers over 16384 bytes skipped: 0; \
             malformed header lines skipped: 1.",
            DISCOVER_NOTE,
            LEGAL_NOTICE,
        ]
    );
}

#[test]
fn the_json_report_holds_the_same_counts() {
    let (_, json) = reports(FIXTURE);
    assert_eq!(
        json,
        json!({
            "messages": 20,
            "entries": [
                { "id": "seek-au", "name": "SEEK", "messages": 3 },
                {
                    "id": "everyday-rewards-au",
                    "name": "Woolworths Group (Woolworths, Everyday Rewards, BIG W)",
                    "messages": 1
                },
            ],
            "senders": [
                { "domain": "news.shop.example", "messages": 4 },
                { "domain": "deals.travel.invalid", "messages": 3 },
                { "domain": "updates.club.example", "messages": 2 },
                { "domain": "e.coles.com.au", "messages": 1 },
                { "domain": "qantas.com.au", "messages": 1 },
                { "domain": "weekly.digest.example", "messages": 1 },
            ],
            "sender_limit": 10_000,
            "messages_not_kept": 0,
            "no_sender_domain": 1,
            "skipped": { "long_headers": 0, "malformed_header_lines": 1 },
            "read": DISCOVER_NOTE,
            "notice": LEGAL_NOTICE,
        })
    );
}

#[test]
fn a_mailbox_with_no_match_and_no_bulk_mail_says_so() {
    let (text, json) = reports(&format!("{SEP}From: pal@friend.example\n\nhello\n"));
    assert_eq!(
        text[..2],
        [
            "No sender domain in these headers matches a register entry's.",
            "No other bulk sender.",
        ]
    );
    assert_eq!(json["entries"], json!([]));
    assert_eq!(json["senders"], json!([]));
}

/// Past [`MAX_SENDERS`] domains, a new bulk sender is counted as not kept, whilst one
/// already kept is still counted; the text lists a shortlist and says what it left out.
#[test]
fn bulk_sender_domains_stop_at_the_limit_with_a_message() {
    let message = |n: usize| {
        format!("{SEP}From: x@s{n}.example\nList-Unsubscribe: <mailto:u@s{n}.example>\n\n")
    };
    let mbox: String = (0..MAX_SENDERS + 3).chain([0]).map(message).collect();
    let (text, json) = reports(&mbox);
    assert_eq!(json["senders"].as_array().unwrap().len(), MAX_SENDERS);
    assert_eq!(
        json["senders"][0],
        json!({ "domain": "s0.example", "messages": 2 })
    );
    assert_eq!(json["messages_not_kept"], 3);
    assert!(text.contains(&"... and 9975 more; --json lists them all.".to_owned()));
    assert!(text.contains(
        &"Kept 10000 sender domains, the most HadesHelm keeps; 3 messages from further domains \
          are not counted above."
            .to_owned()
    ));
    assert_eq!(
        text.iter().filter(|l| l.starts_with("sender  ")).count(),
        SHORTLIST
    );
}

#[test]
fn a_file_that_is_not_an_mbox_is_an_error() {
    let register = built_in_register().unwrap();
    let error = tally(&register, &b"\x00\x01binary"[..]).err();
    assert_eq!(
        error.as_deref(),
        Some(
            "cannot read the mailbox file: not an mbox file: it does not start with a `From ` line"
        )
    );
}

/// The report says where a domain appears and nothing about what a business is or must do.
#[test]
fn discover_makes_no_legal_claim_about_a_sender() {
    let empty = format!("{SEP}From: pal@friend.example\n");
    for mbox in [FIXTURE, empty.as_str()] {
        let (text, json) = reports(mbox);
        let all = format!("{}\n{json}", text.join("\n")).to_lowercase();
        for claim in [
            "broker",
            "must",
            "comply",
            "obliged",
            "obligation",
            "required",
            "breach",
            "unlawful",
            "illegal",
            "privacy act",
            "app 7",
        ] {
            assert!(!all.contains(claim), "{claim}");
        }
        assert!(all.contains("does not show that the business sent the message"));
        assert!(all.contains("not legal advice"));
    }
}
