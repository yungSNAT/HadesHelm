// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `discover`'s matching and report, on invented mailboxes and the built-in register.

use std::collections::BTreeMap;

use super::*;
use crate::core::register::{Effort, ExemptionRisk, Obsolete, ObsoleteReason, Priority, Quality};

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

/// An entry's domains come from its email addresses, web forms, page to check and sources,
/// without `www.`, and only where a label of the host is one of its names.
#[test]
fn an_entrys_domains_are_its_hosts_that_carry_its_name() {
    for (id, domains) in [
        ("seek-au", vec!["au.seek.com", "seek.com.au"]),
        ("acxiom-au", vec!["acxiom.com"]),
        ("coles-au", vec!["coles.com.au"]),
        (
            "everyday-rewards-au",
            vec!["woolworths.com.au", "woolworthsgroup.com.au"],
        ),
        ("hertz-australia-au", vec!["hertz.com", "hertz.com.au"]),
        ("myer-one-au", vec!["myer.com.au"]),
        (
            "qantas-frequent-flyer-au",
            vec!["qantas.com", "qantas.com.au"],
        ),
        ("jetstar-au", vec!["jetstar.com"]),
        ("chandler-macleod-au", vec!["chandlermacleod.com"]),
        ("rea-group-au", vec!["rea-group.com"]),
        (
            "a2b-13cabs-au",
            vec!["13cabs.com.au", "a2baustralia.com", "cabcharge.com.au"],
        ),
        ("agl-energy-au", vec!["agl.com.au"]),
        ("australia-post-au", vec!["auspost.com.au"]),
        ("australian-clinical-labs-au", vec!["clinicallabs.com.au"]),
        ("cba-au", vec!["cba.com.au", "commbank.com.au"]),
        ("iag-au", vec!["iag.com.au", "nrma.com.au"]),
        (
            "indeed-au",
            vec!["indeed.com", "indeedemail.com", "indeedmail.com"],
        ),
        (
            "latitude-au",
            vec!["latitudefinancial.com", "latitudefinancial.com.au"],
        ),
        ("snovio-au", vec!["snov.io"]),
    ] {
        assert_eq!(entry_domains(&entry(id)), domains, "{id}");
    }
    let register = built_in_register().unwrap();
    for item in register.entries.values().filter(|e| e.obsolete.is_none()) {
        assert!(!entry_domains(item).is_empty(), "unmatched: {}", item.id);
    }
}

/// An entry with no name-carrying host and no verified `sender_domains` stays unmatched.
#[test]
fn an_unsupported_entry_stays_unmatched() {
    let mut item = entry("indeed-au");
    item.sender_domains.clear();
    assert_eq!(entry_domains(&item), Vec::<String>::new());
}

/// An id's first part counts as a name only from [`MIN_ID_TOKEN`] characters.
#[test]
fn a_short_first_part_of_an_id_is_not_a_name() {
    assert!(names(&entry("hertz-australia-au")).contains(&"hertz".to_owned()));
    assert!(!names(&entry("agl-energy-au")).contains(&"agl".to_owned()));
}

/// Hosts in the register that belong to a parent company or a vendor are no entry's own
/// domain, `qantas.com.au` is not Jetstar's, and 2 entries overlap on a domain only where
/// it carries both their names.
#[test]
fn no_entry_claims_a_vendor_or_parent_host_or_another_entrys_domain() {
    let register = built_in_register().unwrap();
    let owned: Vec<(&Entry, String)> = register
        .entries
        .values()
        .flat_map(|e| entry_domains(e).into_iter().map(move |d| (e, d)))
        .collect();
    for host in [
        "privacyportal-eu.onetrust.com",
        "storage.pardot.com",
        "submit-irm.trustarc.com",
        "privacy-central.eu.securiti.ai",
        "costar.com",
        "dyedurham.com",
        "rgfstaffing.com.au",
        "hrtechprivacy.com",
        "requests.hrtechprivacy.com",
        "mynrma.com.au",
        "latitudefs.zendesk.com",
        "cba-invest.com",
        "aglenery.com.au",
        "latetudefinancial.com",
        "lndeed.com",
    ] {
        for (entry, own) in &owned {
            assert!(
                !within(host, own) && !within(own, host),
                "{host}: {}",
                entry.id
            );
        }
    }
    assert!(!entry_domains(&entry("jetstar-au")).contains(&"qantas.com.au".to_owned()));
    for (entry, own) in &owned {
        for (other, theirs) in &owned {
            assert!(
                entry.id == other.id || !within(own, theirs) || carries(own, &names(other)),
                "{own} ({}), {theirs} ({})",
                entry.id,
                other.id
            );
        }
    }
}

/// Ambiguous, spoofed, lookalike and non-`From` headers in a synthetic mailbox never
/// misattribute a message to a register entry.
#[test]
fn ambiguous_and_spoofed_headers_do_not_misattribute() {
    let spoofs = [
        "From: \"alerts@cba.com.au\" <phish@fake.invalid>\n",
        "From: (donotreply@nrma.com.au) <phish@fake.invalid>\n",
        "From: privacy@auspost.com.au <phish@fake.invalid>\n",
        "From: \"quoted <fake@indeed.com>\" <phish@fake.invalid>\n",
        "From: real@fake.invalid\nFrom: spoof@cba.com.au\n",
        "From: first@friend.example, second@cba.com.au\n",
        "From: pal@friend.example\nSender: a@cba.com.au\nReply-To: b@auspost.com.au\nReturn-Path: <c@nrma.com.au>\n",
        "From: Alerts: a@cba.com.au;\n",
        "From: news@evil.example\nList-Unsubscribe: <https://auspost.com.au@evil.example/u>, <https://evil.example/u?next=https://cba.com.au>\n",
        "From: notice@hrtechprivacy.com\n",
        "From: club@mynrma.com.au\n",
        "From: support@latitudefs.zendesk.com\n",
        "From: alert@cba-invest.com\n",
        "From: bill@aglenery.com.au\n",
        "From: scam@latetudefinancial.com\n",
        "From: jobs@lndeed.com\n",
    ];
    let spoof_mbox: String = spoofs
        .iter()
        .map(|h| format!("{SEP}{h}\nbody\n\n"))
        .collect();
    let (_, spoof_json) = reports(&spoof_mbox);
    assert_eq!(spoof_json["entries"], json!([]));
    assert_eq!(spoof_json["messages"], spoofs.len());
    assert_eq!(spoof_json["no_sender_domain"], 1);
    assert_eq!(
        spoof_json["senders"],
        json!([{ "domain": "evil.example", "messages": 1 }])
    );
}

/// Verified sender domains match across encoded display names, case, trailing dots,
/// subdomains and `List-Unsubscribe` headers without misclassifying relay domains.
#[test]
fn verified_sender_domains_match_across_headers_and_subdomains() {
    let verified_mbox = [
        "From: =?UTF-8?Q?Indeed?= <Jobs@INDEEDEMAIL.COM.>\n",
        "From: alerts@mail.indeedmail.com\n",
        "From: <donotreply@onlineaccount.nrma.com.au> (spoof@mynrma.com.au)\n",
        "From: mailer@relay.example\nList-Unsubscribe: <https://www.commbank.com.au/unsub>, <mailto:u@snov.io>\n",
        "From: notices@alerts.auspost.com.au\n",
        "From: bills@agl.com.au\n",
        "From: results@clinicallabs.com.au\n",
        "From: alerts@latitudefinancial.com\n",
        "From: receipts@13cabs.com.au\n",
    ]
    .iter()
    .map(|h| format!("{SEP}{h}\nbody\n\n"))
    .collect::<String>();
    let (_, verified_json) = reports(&verified_mbox);
    assert_eq!(verified_json["senders"], json!([]));
    assert_eq!(
        verified_json["entries"],
        json!([
            { "id": "indeed-au", "name": "Indeed", "messages": 2 },
            { "id": "a2b-13cabs-au", "name": "13cabs and Cabcharge (A2B Australia)", "messages": 1 },
            { "id": "agl-energy-au", "name": "AGL Energy", "messages": 1 },
            { "id": "australia-post-au", "name": "Australia Post (data services, National Change of Address)", "messages": 1 },
            { "id": "australian-clinical-labs-au", "name": "Australian Clinical Labs", "messages": 1 },
            { "id": "cba-au", "name": "Commonwealth Bank of Australia", "messages": 1 },
            { "id": "iag-au", "name": "NRMA Insurance (IAG)", "messages": 1 },
            { "id": "latitude-au", "name": "Latitude Financial Services", "messages": 1 },
            { "id": "snovio-au", "name": "Snov.io", "messages": 1 },
        ])
    );
}

/// Mail from a host an entry lists but does not own matches no entry, and mail from
/// `qantas.com.au` matches Qantas Frequent Flyer but not Jetstar.
#[test]
fn mail_from_a_parent_or_vendor_host_matches_no_entry() {
    let mbox: String = ["rgfstaffing.com.au", "storage.pardot.com", "dyedurham.com"]
        .iter()
        .map(|host| format!("{SEP}From: news@{host}\n\n"))
        .collect();
    let (text, json) = reports(&mbox);
    assert_eq!(
        text[0],
        "No sender domain in these headers matches a current register entry's."
    );
    assert_eq!(json["entries"], json!([]));
    let (_, json) = reports(&format!("{SEP}From: news@qantas.com.au\n"));
    assert_eq!(
        json["entries"],
        json!([{ "id": "qantas-frequent-flyer-au", "name": "Qantas Frequent Flyer", "messages": 1 }])
    );
}

/// A domain 2 entries of the same business carry counts for both.
#[test]
fn a_domain_two_entries_share_matches_both() {
    let (_, json) = reports(&format!("{SEP}From: news@equifax.com.au\n"));
    let ids: Vec<&str> = json["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["equifax-au", "equifax-marketing-au"]);
}

/// A retired entry gets no request, so its mail is listed only as a bulk sender's.
#[test]
fn a_retired_entry_is_never_matched_or_suggested() {
    for (id, domain) in [
        ("infotracer-au", "infotracer.com"),
        ("records-finder-au", "recordsfinder.com"),
    ] {
        assert!(entry_domains(&entry(id)).contains(&domain.to_owned()));
        let mbox =
            format!("{SEP}From: news@{domain}\nList-Unsubscribe: <https://{domain}/u>\n\nhello\n");
        let (text, json) = reports(&mbox);
        assert_eq!(json["entries"], json!([]));
        assert_eq!(
            json["senders"],
            json!([{ "domain": domain, "messages": 1 }])
        );
        let text = text.join("\n");
        assert!(
            !text.contains(id) && !text.contains("hadeshelm plan"),
            "{text}"
        );
    }
}

/// Where a retired entry shares a domain with the entry that replaced it, only the
/// current one counts.
#[test]
fn a_domain_shared_with_a_retired_entry_matches_the_current_one() {
    let mut register = synthetic_register(&[
        ("current-au", &["shared.example"]),
        ("retired-au", &["shared.example"]),
    ]);
    register.entries.get_mut("retired-au").unwrap().obsolete = Some(Obsolete {
        reason: ObsoleteReason::Merged,
        replaced_by: Some("current-au".to_owned()),
    });
    let counts = assert_parity(&register, vec![msg(Some("shared.example"), &[], true)]);
    assert_eq!(counts.found, [("current-au".to_owned(), 1)]);
    assert!(counts.unmatched_bulk.is_empty());
}

#[test]
fn the_report_lists_matched_entries_then_unrecognised_bulk_senders() {
    let (text, _) = reports(FIXTURE);
    assert_eq!(
        text[..12],
        [
            "Register entries whose own domain matches a sender domain here:",
            "entry   seek-au: SEEK (sender domain matched in 3 messages)",
            "entry   coles-au: Coles Group (Coles, Coles Liquor) (sender domain matched in 2 messages)",
            "entry   everyday-rewards-au: Woolworths Group (Woolworths, Everyday Rewards, BIG W) \
             (sender domain matched in 1 message)",
            "entry   qantas-frequent-flyer-au: Qantas Frequent Flyer (sender domain matched in 1 message)",
            "To see what HadesHelm would draft to them: hadeshelm plan --entry seek-au \
             --entry coles-au --entry everyday-rewards-au --entry qantas-frequent-flyer-au",
            "Other bulk senders, matching no current entry (messages with a List-Unsubscribe header):",
            "sender  news.shop.example (4 messages)",
            "sender  deals.travel.invalid (3 messages)",
            "sender  updates.club.example (2 messages)",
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
                { "id": "coles-au", "name": "Coles Group (Coles, Coles Liquor)", "messages": 2 },
                {
                    "id": "everyday-rewards-au",
                    "name": "Woolworths Group (Woolworths, Everyday Rewards, BIG W)",
                    "messages": 1
                },
                { "id": "qantas-frequent-flyer-au", "name": "Qantas Frequent Flyer", "messages": 1 },
            ],
            "senders": [
                { "domain": "news.shop.example", "messages": 4 },
                { "domain": "deals.travel.invalid", "messages": 3 },
                { "domain": "updates.club.example", "messages": 2 },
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
            "No sender domain in these headers matches a current register entry's.",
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

fn synthetic_register(specs: &[(&str, &[&str])]) -> Register {
    let verified_at = entry("seek-au").verified_at;
    let mut entries = BTreeMap::new();
    for &(id, domains) in specs {
        let item = Entry {
            id: id.to_owned(),
            name: id.to_owned(),
            legal_entity: id.to_owned(),
            abn: None,
            kinds: Vec::new(),
            priority: Priority::Standard,
            quality: Quality::Verified,
            verified_at,
            sources: Vec::new(),
            sender_domains: domains.iter().map(|d| (*d).to_owned()).collect(),
            levers: Vec::new(),
            opt_in_levers: Vec::new(),
            identity_fields: Vec::new(),
            unconfirmed_form_fields: Vec::new(),
            identity_document: None,
            exemption_risk: ExemptionRisk::None,
            escalation: Vec::new(),
            effort: Effort::Easy,
            channels: Vec::new(),
            manual_check: None,
            obsolete: None,
            evidence: Vec::new(),
        };
        entries.insert(id.to_owned(), item);
    }
    Register {
        entries,
        packs: BTreeMap::new(),
    }
}

/// Reference linear scan matching the original `Tally::add` contract.
struct LinearTally<'a> {
    entries: Vec<(&'a Entry, Vec<String>, usize)>,
    senders: HashMap<String, usize>,
    not_kept: usize,
    messages: usize,
    no_domain: usize,
}

impl<'a> LinearTally<'a> {
    fn new(register: &'a Register) -> Self {
        Self {
            entries: register
                .entries
                .values()
                .filter(|entry| entry.obsolete.is_none())
                .map(|entry| (entry, entry_domains(entry), 0))
                .collect(),
            senders: HashMap::new(),
            not_kept: 0,
            messages: 0,
            no_domain: 0,
        }
    }

    fn add(&mut self, sender: &Sender) {
        self.messages += 1;
        let seen: Vec<&String> = sender.from.iter().chain(&sender.unsubscribe).collect();
        let mut matched = false;
        for (_, own, count) in &mut self.entries {
            if seen.iter().any(|d| own.iter().any(|o| within(d, o))) {
                *count += 1;
                matched = true;
            }
        }
        let Some(from) = &sender.from else {
            self.no_domain += 1;
            return;
        };
        if !sender.bulk || matched {
            return;
        }
        let kept = self.senders.len();
        match self.senders.get_mut(from) {
            Some(count) => *count += 1,
            None if kept < MAX_SENDERS => {
                self.senders.insert(from.clone(), 1);
            }
            None => self.not_kept += 1,
        }
    }

    fn found(&self) -> Vec<(&str, usize)> {
        let mut found: Vec<(&str, usize)> = self
            .entries
            .iter()
            .filter(|(_, _, count)| *count > 0)
            .map(|(entry, _, count)| (entry.id.as_str(), *count))
            .collect();
        found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        found
    }

    fn senders(&self) -> Vec<(&str, usize)> {
        let mut senders: Vec<(&str, usize)> =
            self.senders.iter().map(|(d, n)| (d.as_str(), *n)).collect();
        senders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        senders
    }
}

fn msg(from: Option<&str>, unsubscribe: &[&str], bulk: bool) -> Sender {
    Sender {
        from: from.map(str::to_owned),
        unsubscribe: unsubscribe.iter().map(|s| (*s).to_owned()).collect(),
        bulk,
    }
}

struct ParityCounts {
    found: Vec<(String, usize)>,
    unmatched_bulk: Vec<(String, usize)>,
}

fn assert_parity(register: &Register, senders: Vec<Sender>) -> ParityCounts {
    let mut fast = Tally::new(register);
    let mut slow = LinearTally::new(register);
    for sender in senders {
        slow.add(&sender);
        fast.add(sender);
    }
    let fast_found: Vec<(&str, usize)> = fast
        .found()
        .into_iter()
        .map(|(e, n)| (e.id.as_str(), n))
        .collect();
    let slow_found = slow.found();
    assert_eq!(fast_found, slow_found, "matched entries mismatch");
    assert_eq!(
        fast.senders(),
        slow.senders(),
        "unmatched bulk senders mismatch"
    );
    assert_eq!(fast.messages, slow.messages, "message count mismatch");
    assert_eq!(fast.no_domain, slow.no_domain, "no_domain mismatch");
    assert_eq!(fast.not_kept, slow.not_kept, "not_kept mismatch");
    ParityCounts {
        found: fast_found
            .into_iter()
            .map(|(id, n)| (id.to_owned(), n))
            .collect(),
        unmatched_bulk: fast
            .senders()
            .into_iter()
            .map(|(d, n)| (d.to_owned(), n))
            .collect(),
    }
}

#[test]
fn domain_suffixes_yields_exact_dot_boundaries() {
    fn collect(s: &str) -> Vec<&str> {
        domain_suffixes(s).collect()
    }
    assert_eq!(
        collect("a.b.example.com"),
        vec!["a.b.example.com", "b.example.com", "example.com", "com"]
    );
    assert_eq!(
        collect(".example.com"),
        vec![".example.com", "example.com", "com"]
    );
    assert_eq!(collect("a..b"), vec!["a..b", ".b", "b"]);
    assert_eq!(collect("a.b."), vec!["a.b.", "b.", ""]);
    assert_eq!(collect(""), vec![""]);
    assert_eq!(collect("localhost"), vec!["localhost"]);
    assert_eq!(
        collect("sub.bücher.example"),
        vec!["sub.bücher.example", "bücher.example", "example"]
    );
}

fn edge_case_senders() -> Vec<Sender> {
    vec![
        // Overlapping suffixes owned by same entry must count uk-parent once.
        msg(Some("bar.foo.co.uk"), &["co.uk"], true),
        msg(Some("notfoo.co.uk"), &[], true),
        msg(Some("co.uk.evil"), &[], true),
        // Case sensitivity matches `within` byte-for-byte.
        msg(Some("sub.EXAMPLE.COM"), &[], true),
        msg(Some("sub.Example.com"), &[], true),
        msg(Some("sub.example.com"), &[], true),
        // Leading dots, empty labels, trailing dots, empty string, single label.
        msg(Some(".leading.example"), &[], false),
        msg(Some("a..empty.example"), &[], false),
        msg(Some("a.trailing.example."), &[], true),
        msg(Some(""), &[], false),
        msg(Some("sub.localhost"), &[], false),
        // Unicode labels.
        msg(Some("sub.bücher.example"), &[], false),
        msg(Some("notbücher.example"), &[], true),
        // Shared domain increments both entries.
        msg(Some("mail.shared.example"), &[], false),
        // Both `from` and `unsubscribe` matching the same entry counts it once.
        msg(Some("a.example.com"), &["b.example.com"], true),
        // Missing `From:` still matches via `List-Unsubscribe:` and increments no_domain.
        msg(None, &["sub.shared.example"], true),
        // Non-bulk unmatched stays out of `senders`.
        msg(Some("friend.example"), &[], false),
    ]
}

#[test]
fn suffix_lookup_matches_linear_scan_across_edge_cases() {
    let register = synthetic_register(&[
        ("uk-parent", &["co.uk", "foo.co.uk"]),
        ("uk-child", &["foo.co.uk"]),
        ("mixed-case", &["Example.com"]),
        ("lower", &["example.com"]),
        ("shared-a", &["shared.example"]),
        ("shared-b", &["shared.example"]),
        ("leading", &["leading.example"]),
        ("empty-label", &["empty.example"]),
        ("trailing", &["trailing.example"]),
        ("empty-own", &[""]),
        ("single", &["localhost"]),
        ("unicode", &["bücher.example"]),
    ]);
    let parity = assert_parity(&register, edge_case_senders());
    let expected_found: Vec<(String, usize)> = [
        ("empty-own", 2),
        ("lower", 2),
        ("shared-a", 2),
        ("shared-b", 2),
        ("uk-parent", 2),
        ("empty-label", 1),
        ("leading", 1),
        ("mixed-case", 1),
        ("single", 1),
        ("uk-child", 1),
        ("unicode", 1),
    ]
    .into_iter()
    .map(|(id, n)| (id.to_owned(), n))
    .collect();
    let expected_bulk: Vec<(String, usize)> = [
        ("co.uk.evil", 1),
        ("notbücher.example", 1),
        ("sub.EXAMPLE.COM", 1),
    ]
    .into_iter()
    .map(|(d, n)| (d.to_owned(), n))
    .collect();
    assert_eq!(parity.found, expected_found);
    assert_eq!(parity.unmatched_bulk, expected_bulk);
}

#[test]
fn suffix_lookup_matches_linear_scan_on_large_register() {
    let owned: Vec<(String, Vec<String>)> = (0..1_000)
        .map(|i| {
            let group = i % 10;
            (
                format!("broker-{i:04}"),
                vec![
                    format!("b{i}.example"),
                    format!("sub.b{i}.example"),
                    format!("g{group}.co.uk"),
                ],
            )
        })
        .collect();
    let specs: Vec<(&str, Vec<&str>)> = owned
        .iter()
        .map(|(id, domains)| (id.as_str(), domains.iter().map(String::as_str).collect()))
        .collect();
    let spec_refs: Vec<(&str, &[&str])> = specs
        .iter()
        .map(|(id, domains)| (*id, domains.as_slice()))
        .collect();
    let register = synthetic_register(&spec_refs);

    let mut senders = Vec::new();
    for i in 0..500 {
        let from = match i % 5 {
            0 => Some(format!("mail.b{}.example", i * 2)),
            1 => Some(format!("a.sub.b{}.example", i * 2 - 1)),
            2 => Some(format!("news.g{}.co.uk", i % 10)),
            3 => None,
            _ => Some(format!("unmatched-{i}.example")),
        };
        let unsub = if i % 3 == 0 {
            vec![format!("u.b{}.example", (i * 7) % 1_000)]
        } else {
            Vec::new()
        };
        senders.push(Sender {
            from,
            unsubscribe: unsub,
            bulk: i % 2 == 0,
        });
    }
    let parity = assert_parity(&register, senders);
    assert!(!parity.found.is_empty());
}
