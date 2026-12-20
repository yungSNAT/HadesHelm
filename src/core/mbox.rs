// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Sender domains from the header blocks of an mbox file, read one line at a time.
//!
//! Every line is read to find where messages start, but only each message's first header
//! block is used, and from it only the `From:` and `List-Unsubscribe:` headers. What leaves this module is a domain or a count: never a
//! body, subject, recipient, display name or the part of an address before its `@`.

use std::io::{self, BufRead, Read};

use crate::core::register::is_domain;

/// The longest line, or unfolded header, read in bytes. A longer header is skipped and
/// counted; the rest of a longer line is passed over unread.
pub const MAX_LINE: usize = 16 * 1024;
/// The most `List-Unsubscribe:` domains kept from one message; later ones are passed over.
pub const MAX_UNSUBSCRIBE: usize = 4;

/// What one message's first header block says about who sent it: domains only.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sender {
    /// The domain of the address in the first `From:` header, if it has a readable one.
    pub from: Option<String>,
    /// The first [`MAX_UNSUBSCRIBE`] domains of the mailto and web addresses in
    /// `List-Unsubscribe:` headers.
    pub unsubscribe: Vec<String>,
    /// Whether the message has a `List-Unsubscribe:` header, as bulk mail does.
    pub bulk: bool,
}

/// Header lines passed over unread.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// Headers longer than [`MAX_LINE`].
    pub long: usize,
    /// Lines in a header block that are neither a header nor its continuation.
    pub malformed: usize,
}

/// The message being read and the header being unfolded.
#[derive(Default)]
struct Message {
    in_headers: bool,
    /// A header has started and not yet been read.
    pending: bool,
    header: Vec<u8>,
    long: bool,
    seen_from: bool,
    sender: Sender,
}

impl Message {
    fn header_line(&mut self, line: &[u8], long: bool, skipped: &mut Skipped) {
        if line.is_empty() {
            self.flush(skipped);
            self.in_headers = false;
        } else if line.starts_with(b" ") || line.starts_with(b"\t") {
            if !self.pending {
                skipped.malformed += 1;
            } else if long || self.header.len() + line.len() > MAX_LINE {
                self.long = true;
            } else if !self.long {
                self.header.extend_from_slice(line);
            }
        } else {
            self.flush(skipped);
            self.pending = true;
            self.long = long;
            if !long {
                self.header.extend_from_slice(line);
            }
        }
    }

    /// Read the header unfolded so far, if any.
    fn flush(&mut self, skipped: &mut Skipped) {
        if !std::mem::take(&mut self.pending) {
            return;
        }
        let header = std::mem::take(&mut self.header);
        if std::mem::take(&mut self.long) {
            skipped.long += 1;
            return;
        }
        let Some((name, value)) = split_header(&header) else {
            skipped.malformed += 1;
            return;
        };
        let value = String::from_utf8_lossy(value);
        if name.eq_ignore_ascii_case(b"from") && !std::mem::replace(&mut self.seen_from, true) {
            self.sender.from = from_domain(&value);
        } else if name.eq_ignore_ascii_case(b"list-unsubscribe") {
            self.sender.bulk = true;
            for domain in unsubscribe_domains(&value) {
                if self.sender.unsubscribe.len() == MAX_UNSUBSCRIBE {
                    break;
                }
                if !self.sender.unsubscribe.contains(&domain) {
                    self.sender.unsubscribe.push(domain);
                }
            }
        }
    }

    fn finish(mut self, skipped: &mut Skipped) -> Sender {
        self.flush(skipped);
        self.sender
    }
}

/// Read `reader` as an mbox file, handing `each` the sender of every message in turn.
///
/// A message starts at a `From ` line holding a time (`hh:mm`) at the start of the file,
/// after a blank line or in a header block; `>From ` is a body line. Fails on a read error
/// or on input that does not start with such a line once blank lines are passed.
pub fn read(mut reader: impl BufRead, mut each: impl FnMut(Sender)) -> Result<Skipped, String> {
    let mut skipped = Skipped::default();
    let mut line = Vec::new();
    let mut message: Option<Message> = None;
    let mut boundary = true;
    while let Some(long) = next_line(&mut reader, &mut line).map_err(|e| e.to_string())? {
        let in_headers = message.as_ref().is_some_and(|m| m.in_headers);
        if !long && (boundary || in_headers) && is_separator(&line) {
            if let Some(done) = message.take() {
                each(done.finish(&mut skipped));
            }
            message = Some(Message {
                in_headers: true,
                ..Message::default()
            });
            boundary = false;
            continue;
        }
        boundary = line.is_empty();
        match &mut message {
            Some(m) if m.in_headers => m.header_line(&line, long, &mut skipped),
            Some(_) => {}
            None if boundary => {}
            None => return Err("not an mbox file: it does not start with a `From ` line".into()),
        }
    }
    if let Some(done) = message {
        each(done.finish(&mut skipped));
    }
    Ok(skipped)
}

/// Read the next line into `line` without its line ending, keeping at most [`MAX_LINE`]
/// bytes. `None` at the end of the input, else whether the line was longer.
fn next_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<Option<bool>> {
    line.clear();
    if reader
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', line)?
        == 0
    {
        return Ok(None);
    }
    let ended = line.ends_with(b"\n");
    let long = !ended && line.len() > MAX_LINE;
    if long {
        skip_line(reader)?;
    }
    if ended {
        line.pop();
    }
    if line.ends_with(b"\r") {
        line.pop();
    }
    Ok(Some(long))
}

/// Pass over the rest of a line, a buffer at a time.
fn skip_line(reader: &mut impl BufRead) -> io::Result<()> {
    loop {
        let buffer = reader.fill_buf()?;
        let Some(end) = buffer.iter().position(|&b| b == b'\n') else {
            let all = buffer.len();
            reader.consume(all);
            if all == 0 {
                return Ok(());
            }
            continue;
        };
        reader.consume(end + 1);
        return Ok(());
    }
}

/// `From `, then somewhere a time such as `12:34`, as mbox separator lines have.
fn is_separator(line: &[u8]) -> bool {
    line.starts_with(b"From ")
        && line.windows(5).any(|w| {
            w[0].is_ascii_digit()
                && w[1].is_ascii_digit()
                && w[2] == b':'
                && w[3].is_ascii_digit()
                && w[4].is_ascii_digit()
        })
}

/// A header's name and value: a name of printable ASCII other than `:`, then `:`.
fn split_header(header: &[u8]) -> Option<(&[u8], &[u8])> {
    let colon = header.iter().position(|&b| b == b':')?;
    let (name, value) = (header[..colon].trim_ascii_end(), &header[colon + 1..]);
    (!name.is_empty() && name.iter().all(|&b| b.is_ascii_graphic())).then_some((name, value))
}

/// The domain of the first address in a `From:` value: the one in angle brackets, else
/// the text before any comma, leaving out quoted strings and comments.
fn from_domain(value: &str) -> Option<String> {
    let (mut quoted, mut escaped, mut depth) = (false, false, 0_usize);
    let mut bare = String::new();
    let mut angle: Option<String> = None;
    for c in value.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted || depth > 0 => escaped = true,
            '"' if depth == 0 => quoted = !quoted,
            _ if quoted => {}
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            '<' => angle = Some(String::new()),
            '>' if angle.is_some() => break,
            ',' if angle.is_none() => break,
            c => angle.as_mut().unwrap_or(&mut bare).push(c),
        }
    }
    address_domain(&angle.unwrap_or(bare))
}

/// The domains of the `<mailto:...>` and `<http(s)://...>` addresses in a
/// `List-Unsubscribe:` value.
fn unsubscribe_domains(value: &str) -> Vec<String> {
    value
        .split('<')
        .skip(1)
        .filter_map(|part| part.split_once('>'))
        .filter_map(|(target, _)| {
            let target = target.trim();
            match scheme(target, "mailto:") {
                Some(rest) => address_domain(rest.split('?').next().unwrap_or_default()),
                None => url_domain(target),
            }
        })
        .collect()
}

/// The domain of an email address, if it has one.
pub(crate) fn address_domain(address: &str) -> Option<String> {
    address.rsplit_once('@').and_then(|(_, host)| domain(host))
}

/// The domain of an `https://` or `http://` URL's host, if it has one.
pub(crate) fn url_domain(url: &str) -> Option<String> {
    let rest = scheme(url, "https://").or_else(|| scheme(url, "http://"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    domain(host.split(':').next().unwrap_or_default())
}

/// `target` after `scheme`, matched in any letter case.
fn scheme<'a>(target: &'a str, scheme: &str) -> Option<&'a str> {
    let (head, rest) = target.split_at_checked(scheme.len())?;
    head.eq_ignore_ascii_case(scheme).then_some(rest)
}

/// A host name in lowercase without a final dot, if it is a domain name.
fn domain(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    is_domain(&host).then_some(host)
}

#[cfg(test)]
mod tests;
