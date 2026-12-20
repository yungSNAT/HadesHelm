// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `discover`: the register entries, and other bulk senders, whose domains appear in the
//! headers of a mailbox file.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};

use super::*;
use crate::core::mbox::{self, MAX_LINE, Sender, Skipped};

/// The most bulk sender domains outside the register that `discover` keeps.
const MAX_SENDERS: usize = 10_000;
/// The bulk senders the text report lists; `--json` lists every one kept.
const SHORTLIST: usize = 25;
const DISCOVER_NOTE: &str = "HadesHelm read every line only to find where each message \
                             starts, used only the From and List-Unsubscribe headers, kept only \
                             their domains and counts, and wrote nothing. A match is on the \
                             sender's domain alone: From headers are not authenticated, so it \
                             does not show that the business sent the message, and it does \
                             not show that the business holds your details.";
const SENDER_NOTE: &str = "A sender here is only a domain that sent bulk mail; HadesHelm knows \
                           nothing else about it. To look for its business in the register by \
                           name: hadeshelm registry list --query <name>";

/// Counts from the headers read: domains and numbers only.
struct Tally<'a> {
    /// Each register entry, its own domains and the messages that matched them.
    entries: Vec<(&'a Entry, Vec<String>, usize)>,
    /// Messages from bulk senders matching no entry, by the domain in `From:`.
    senders: HashMap<String, usize>,
    /// Messages from a bulk sender left out once `senders` held [`MAX_SENDERS`] domains.
    not_kept: usize,
    messages: usize,
    /// Messages with no `From:` domain that could be read.
    no_domain: usize,
    skipped: Skipped,
}

impl Tally<'_> {
    fn add(&mut self, sender: Sender) {
        self.messages += 1;
        let seen: Vec<&String> = sender.from.iter().chain(&sender.unsubscribe).collect();
        let mut matched = false;
        for (_, own, count) in &mut self.entries {
            if seen.iter().any(|d| own.iter().any(|o| within(d, o))) {
                *count += 1;
                matched = true;
            }
        }
        let Some(from) = sender.from else {
            self.no_domain += 1;
            return;
        };
        if !sender.bulk || matched {
            return;
        }
        let kept = self.senders.len();
        match self.senders.get_mut(&from) {
            Some(count) => *count += 1,
            None if kept < MAX_SENDERS => {
                self.senders.insert(from, 1);
            }
            None => self.not_kept += 1,
        }
    }

    /// The entries that matched, most messages first.
    fn found(&self) -> Vec<(&Entry, usize)> {
        let mut found: Vec<(&Entry, usize)> = self
            .entries
            .iter()
            .filter(|(_, _, count)| *count > 0)
            .map(|(entry, _, count)| (*entry, *count))
            .collect();
        found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        found
    }

    /// The bulk senders outside the register, most messages first.
    fn senders(&self) -> Vec<(&str, usize)> {
        let mut senders: Vec<(&str, usize)> =
            self.senders.iter().map(|(d, n)| (d.as_str(), *n)).collect();
        senders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        senders
    }
}

pub(super) fn discover(args: &DiscoverArgs) -> Result<(), String> {
    let register = built_in_register()?;
    let file = std::fs::File::open(&args.mbox).map_err(cannot_read)?;
    let tally = tally(&register, BufReader::new(file))?;
    if args.json {
        println!("{}", tally_json(&tally));
    } else {
        println!("{}", tally_text(&tally).join("\n"));
    }
    Ok(())
}

fn cannot_read(e: impl std::fmt::Display) -> String {
    format!("cannot read the mailbox file: {e}")
}

/// Read the mbox in `reader` and count, by domain, who sent each message.
fn tally(register: &Register, reader: impl BufRead) -> Result<Tally<'_>, String> {
    let mut tally = Tally {
        entries: register
            .entries
            .values()
            .map(|entry| (entry, entry_domains(entry), 0))
            .collect(),
        senders: HashMap::new(),
        not_kept: 0,
        messages: 0,
        no_domain: 0,
        skipped: Skipped::default(),
    };
    let skipped = mbox::read(reader, |sender| tally.add(sender)).map_err(cannot_read)?;
    tally.skipped = skipped;
    Ok(tally)
}

/// An entry's own domains: the domains of its email addresses and page to check, without a
/// leading `www.`, that carry its name (see [`names`]). Web forms and sources are left out,
/// and so is a host without the name, as many are a parent's or a vendor's.
fn entry_domains(entry: &Entry) -> Vec<String> {
    let names = names(entry);
    let emails = entry
        .channels
        .iter()
        .filter(|c| c.kind == ChannelKind::Email)
        .filter_map(|c| mbox::address_domain(&c.address));
    let pages = entry
        .manual_check
        .iter()
        .filter_map(|c| mbox::url_domain(&c.url));
    let mut domains: Vec<String> = emails
        .chain(pages)
        .map(|domain| domain.strip_prefix("www.").unwrap_or(&domain).to_owned())
        .filter(|domain| {
            domain
                .split('.')
                .any(|label| names.contains(&letters(label)))
        })
        .collect();
    domains.sort();
    domains.dedup();
    domains
}

/// An entry's names, as [`letters`] gives them: its id without `-au`, and each part of its
/// name between brackets, commas and semicolons, so `Woolworths Group (Woolworths, BIG W)`
/// gives `woolworthsgroup`, `woolworths` and `bigw`.
fn names(entry: &Entry) -> Vec<String> {
    let id = entry.id.strip_suffix("-au").unwrap_or(&entry.id);
    std::iter::once(id)
        .chain(entry.name.split(['(', ')', ',', ';']))
        .map(letters)
        .collect()
}

/// `text`'s ASCII letters, in lowercase, and digits.
fn letters(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Whether `sender` is the domain `own` or a subdomain of it.
fn within(sender: &str, own: &str) -> bool {
    sender
        .strip_suffix(own)
        .is_some_and(|head| head.is_empty() || head.ends_with('.'))
}

fn messages(n: usize) -> String {
    format!("{n} {}", if n == 1 { "message" } else { "messages" })
}

fn tally_text(tally: &Tally) -> Vec<String> {
    let mut lines = Vec::new();
    let found = tally.found();
    if found.is_empty() {
        lines.push("No sender domain in these headers matches a register entry's.".to_owned());
    } else {
        lines.push("Register entries whose own domain matches a sender domain here:".to_owned());
        for (entry, n) in &found {
            lines.push(format!(
                "entry   {}: {} (sender domain matched in {})",
                entry.id,
                entry.name,
                messages(*n)
            ));
        }
        let ids: String = found
            .iter()
            .map(|(e, _)| format!(" --entry {}", e.id))
            .collect();
        lines.push(format!(
            "To see what HadesHelm would draft to them: hadeshelm plan{ids}"
        ));
    }
    sender_lines(tally, &mut lines);
    lines.push(format!(
        "Read {}; no readable sender domain: {}; headers over {MAX_LINE} bytes skipped: {}; \
         malformed header lines skipped: {}.",
        messages(tally.messages),
        tally.no_domain,
        tally.skipped.long,
        tally.skipped.malformed
    ));
    lines.push(DISCOVER_NOTE.to_owned());
    lines.push(LEGAL_NOTICE.to_owned());
    lines
}

/// The shortlist of bulk senders outside the register, and any domains not kept.
fn sender_lines(tally: &Tally, lines: &mut Vec<String>) {
    let senders = tally.senders();
    if senders.is_empty() {
        lines.push("No other bulk sender.".into());
    } else {
        lines.push(
            "Other bulk senders, matching no entry (messages with a List-Unsubscribe header):"
                .into(),
        );
        for (domain, n) in senders.iter().take(SHORTLIST) {
            lines.push(format!("sender  {domain} ({})", messages(*n)));
        }
        if senders.len() > SHORTLIST {
            let more = senders.len() - SHORTLIST;
            lines.push(format!("... and {more} more; --json lists them all."));
        }
        lines.push(SENDER_NOTE.to_owned());
    }
    if tally.not_kept > 0 {
        lines.push(format!(
            "Kept {MAX_SENDERS} sender domains, the most HadesHelm keeps; {} from further \
             domains are not counted above.",
            messages(tally.not_kept)
        ));
    }
}

fn tally_json(tally: &Tally) -> Value {
    let entries: Vec<Value> = tally
        .found()
        .into_iter()
        .map(|(e, n)| json!({ "id": e.id, "name": e.name, "messages": n }))
        .collect();
    let senders: Vec<Value> = tally
        .senders()
        .into_iter()
        .map(|(domain, n)| json!({ "domain": domain, "messages": n }))
        .collect();
    json!({
        "messages": tally.messages,
        "entries": entries,
        "senders": senders,
        "sender_limit": MAX_SENDERS,
        "messages_not_kept": tally.not_kept,
        "no_sender_domain": tally.no_domain,
        "skipped": {
            "long_headers": tally.skipped.long,
            "malformed_header_lines": tally.skipped.malformed,
        },
        "read": DISCOVER_NOTE,
        "notice": LEGAL_NOTICE,
    })
}

#[cfg(test)]
mod tests;
