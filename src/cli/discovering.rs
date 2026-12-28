// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! `discover`: the current register entries, and other bulk senders, whose domains appear
//! in the headers of a mailbox file.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};

use super::*;
use crate::core::mbox::{self, MAX_LINE, Sender, Skipped};

/// The most bulk sender domains matching no current entry that `discover` keeps.
const MAX_SENDERS: usize = 10_000;
/// The bulk senders the text report lists; `--json` lists every one kept.
const SHORTLIST: usize = 25;
const DISCOVER_NOTE: &str = "HadesHelm read every line only to find where each message \
                             starts, used only the From and List-Unsubscribe headers, kept only \
                             their domains and counts, and wrote nothing. A match is on the \
                             sender's domain alone: From headers are not authenticated, so it \
                             does not show that the business sent the message, and it does \
                             not show that the business holds your details.";
const SENDER_NOTE: &str = "A sender here is only a domain that sent bulk mail and \
                           matches no current register entry. To look for its business in the \
                           register by name: hadeshelm registry list --query <name>";

/// One register entry's match count and the last message number counted for it.
struct EntryTally<'a> {
    entry: &'a Entry,
    count: usize,
    last_message: usize,
}

/// Counts from the headers read: domains and numbers only.
struct Tally<'a> {
    /// Each current entry, the messages that matched it and the last message counted.
    entries: Vec<EntryTally<'a>>,
    /// Maps each owned domain to the indices in `entries` that own it.
    by_domain: HashMap<String, Vec<usize>>,
    /// Messages from bulk senders matching no current entry, by the domain in `From:`.
    senders: HashMap<String, usize>,
    /// Messages from a bulk sender left out once `senders` held [`MAX_SENDERS`] domains.
    not_kept: usize,
    messages: usize,
    /// Messages with no `From:` domain that could be read.
    no_domain: usize,
    skipped: Skipped,
}

impl<'a> Tally<'a> {
    fn new(register: &'a Register) -> Self {
        let mut entries = Vec::with_capacity(register.entries.len());
        let mut by_domain: HashMap<String, Vec<usize>> = HashMap::new();
        // A retired entry gets no request, so its mail counts as any other sender's.
        let current = register.entries.values().filter(|e| e.obsolete.is_none());
        for entry in current {
            let idx = entries.len();
            for domain in entry_domains(entry) {
                by_domain.entry(domain).or_default().push(idx);
            }
            entries.push(EntryTally {
                entry,
                count: 0,
                last_message: 0,
            });
        }
        Self {
            entries,
            by_domain,
            senders: HashMap::new(),
            not_kept: 0,
            messages: 0,
            no_domain: 0,
            skipped: Skipped::default(),
        }
    }

    fn add(&mut self, sender: Sender) {
        self.messages += 1;
        let mut matched = false;
        let seen = sender.from.iter().chain(&sender.unsubscribe);
        for domain in seen {
            for suffix in domain_suffixes(domain) {
                let Some(owners) = self.by_domain.get(suffix) else {
                    continue;
                };
                for &idx in owners {
                    let item = &mut self.entries[idx];
                    if item.last_message != self.messages {
                        item.last_message = self.messages;
                        item.count += 1;
                        matched = true;
                    }
                }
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
            .filter(|item| item.count > 0)
            .map(|item| (item.entry, item.count))
            .collect();
        found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        found
    }

    /// The bulk senders matching no current entry, most messages first.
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
    let mut tally = Tally::new(register);
    let skipped = mbox::read(reader, |sender| tally.add(sender)).map_err(cannot_read)?;
    tally.skipped = skipped;
    Ok(tally)
}

/// An entry's own domains: the domains of its email addresses, web forms, page to check and
/// sources, without a leading `www.`, that carry its name (see [`carries`]), plus any
/// verified `sender_domains` declared on the entry. A host without the name is left out
/// wherever it appears unless explicitly verified, as many are a parent's or a vendor's.
fn entry_domains(entry: &Entry) -> Vec<String> {
    let names = names(entry);
    let channels = entry.channels.iter().filter_map(|c| match c.kind {
        ChannelKind::Email => mbox::address_domain(&c.address),
        ChannelKind::WebForm => mbox::url_domain(&c.address),
        ChannelKind::Post | ChannelKind::Phone => None,
    });
    let pages = entry
        .manual_check
        .iter()
        .map(|c| &c.url)
        .chain(&entry.sources)
        .filter_map(|url| mbox::url_domain(url));
    let mut domains: Vec<String> = channels
        .chain(pages)
        .map(|domain| domain.strip_prefix("www.").unwrap_or(&domain).to_owned())
        .filter(|domain| carries(domain, &names))
        .chain(entry.sender_domains.iter().cloned())
        .collect();
    domains.sort();
    domains.dedup();
    domains
}

/// The shortest first part of an id that counts as a name on its own.
const MIN_ID_TOKEN: usize = 4;

/// An entry's names, as [`letters`] gives them: its id without `-au`, the id's first
/// hyphen-separated part if it has at least [`MIN_ID_TOKEN`] characters, and each part of
/// its name between brackets, commas and semicolons. So `myer-one-au` gives `myerone` and
/// `myer`, and `Woolworths Group (Woolworths, BIG W)` gives `woolworthsgroup`, `woolworths`
/// and `bigw`.
fn names(entry: &Entry) -> Vec<String> {
    let id = entry.id.strip_suffix("-au").unwrap_or(&entry.id);
    let first = id.split('-').next().filter(|t| t.len() >= MIN_ID_TOKEN);
    std::iter::once(id)
        .chain(first)
        .chain(entry.name.split(['(', ')', ',', ';']))
        .map(letters)
        .collect()
}

/// Whether a label of `host`, as [`letters`] gives it, is one of `names`.
fn carries(host: &str, names: &[String]) -> bool {
    host.split('.').any(|label| names.contains(&letters(label)))
}

/// `text`'s ASCII letters, in lowercase, and digits.
fn letters(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `domain` itself and each parent suffix after a dot.
fn domain_suffixes(domain: &str) -> impl Iterator<Item = &str> {
    std::iter::once(domain).chain(domain.match_indices('.').map(|(i, _)| &domain[i + 1..]))
}

/// Whether `sender` is the domain `own` or a subdomain of it.
#[cfg(test)]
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
        lines.push(
            "No sender domain in these headers matches a current register entry's.".to_owned(),
        );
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

/// The shortlist of bulk senders matching no current entry, and any domains not kept.
fn sender_lines(tally: &Tally, lines: &mut Vec<String>) {
    let senders = tally.senders();
    if senders.is_empty() {
        lines.push("No other bulk sender.".into());
    } else {
        lines.push(
            "Other bulk senders, matching no current entry (messages with a List-Unsubscribe header):"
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
