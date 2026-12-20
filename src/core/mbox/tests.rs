// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! The mbox reader, on invented mailboxes.

use std::io::{BufReader, Read};

use super::*;

const SEP: &str = "From MAILER-DAEMON Mon Dec 14 09:30:00 2026\n";

/// The senders in `mbox` and the header lines skipped.
fn senders(mbox: &[u8]) -> (Vec<Sender>, Skipped) {
    let mut found = Vec::new();
    let skipped = read(mbox, |sender| found.push(sender)).expect("an mbox");
    (found, skipped)
}

/// The `From:` domains of the messages in `mbox`.
fn froms(mbox: &str) -> Vec<Option<String>> {
    senders(mbox.as_bytes())
        .0
        .into_iter()
        .map(|s| s.from)
        .collect()
}

fn some(domain: &str) -> Option<String> {
    Some(domain.to_owned())
}

#[test]
fn messages_split_only_at_a_from_line_on_a_message_boundary() {
    let mbox = format!(
        "\n\n{SEP}From: a@one.example\n\nbody\nFrom x Mon Dec 14 09:30:00 2026\n\n\
         From here on, a line with no time\n\n{SEP}From: b@two.example\n\nbody\n"
    );
    assert_eq!(froms(&mbox), [some("one.example"), some("two.example")]);
}

#[test]
fn an_escaped_from_line_in_a_body_is_not_a_separator() {
    let mbox = format!(
        "{SEP}From: a@one.example\n\n>From x Mon Dec 14 09:30:00 2026\nFrom: b@forged.example\n\n\
         >>From y Mon Dec 14 09:31:00 2026\n"
    );
    assert_eq!(froms(&mbox), [some("one.example")]);
}

#[test]
fn a_separator_in_a_header_block_starts_the_next_message() {
    let mbox = format!("{SEP}From: a@one.example\n{SEP}From: b@two.example\n");
    assert_eq!(froms(&mbox), [some("one.example"), some("two.example")]);
}

#[test]
fn folded_headers_are_unfolded() {
    let mbox = format!(
        "{SEP}From: \"Pat\"\n\t<p@one.example>\nList-Unsubscribe:\n <mailto:x@two.example>,\n \
         <https://u.three.example:8443/x>\n\nbody\n"
    );
    let (found, skipped) = senders(mbox.as_bytes());
    assert_eq!(
        found,
        [Sender {
            from: some("one.example"),
            unsubscribe: vec!["two.example".into(), "u.three.example".into()],
            bulk: true,
        }]
    );
    assert_eq!(skipped, Skipped::default());
}

#[test]
fn header_names_are_read_in_any_letter_case() {
    let mbox = format!("{SEP}fRoM: p@one.example\nLIST-unsubscribe: <HTTPS://U@Two.Example/x>\n");
    let (found, _) = senders(mbox.as_bytes());
    assert_eq!(found[0].from, some("one.example"));
    assert_eq!(found[0].unsubscribe, ["two.example"]);
}

#[test]
fn only_the_first_header_block_and_its_first_from_are_read() {
    let mbox = format!(
        "{SEP}From: p@one.example\nFrom: q@second.example\n\n---------- Forwarded message\n\
         From: x@forwarded.example\nList-Unsubscribe: <mailto:a@forwarded.example>\n\n\
         From: y@forwarded.example\n"
    );
    assert_eq!(
        senders(mbox.as_bytes()).0,
        [Sender {
            from: some("one.example"),
            ..Sender::default()
        }]
    );
}

#[test]
fn crlf_line_endings_are_read_as_line_ends() {
    let mbox = format!(
        "{}List-Unsubscribe: <mailto:u@two.example>\r\nFrom: p@one.example\r\n\r\n\
         From: x@body.example\r\n",
        SEP.replace('\n', "\r\n")
    );
    let (found, _) = senders(mbox.as_bytes());
    assert_eq!(found[0].from, some("one.example"));
    assert_eq!(found[0].unsubscribe, ["two.example"]);
    assert!(found[0].bulk);
}

#[test]
fn a_repeated_unsubscribe_domain_is_kept_once() {
    let mbox = format!(
        "{SEP}List-Unsubscribe: <mailto:a@one.example>, <https://one.example/u>\n\
         List-Unsubscribe: <mailto:b@one.example>\n"
    );
    assert_eq!(senders(mbox.as_bytes()).0[0].unsubscribe, ["one.example"]);
}

/// However many `List-Unsubscribe:` headers a message has, it keeps at most
/// [`MAX_UNSUBSCRIBE`] domains: the first ones read.
#[test]
fn unsubscribe_domains_stop_at_the_limit() {
    let headers: String = (0..1000)
        .map(|n| format!("List-Unsubscribe: <mailto:u@d{n}.example>\n"))
        .collect();
    let (found, _) = senders(format!("{SEP}{headers}From: p@one.example\n").as_bytes());
    assert_eq!(
        found[0].unsubscribe,
        ["d0.example", "d1.example", "d2.example", "d3.example"]
    );
    assert_eq!(found[0].unsubscribe.len(), MAX_UNSUBSCRIBE);
    assert_eq!(found[0].from, some("one.example"));
}

#[test]
fn a_mailbox_with_no_final_newline_is_read_to_its_end() {
    let mbox = format!(
        "{SEP}From: p@one.example\n\nbody\n\n{SEP}List-Unsubscribe: <mailto:u@two.example>"
    );
    let (found, skipped) = senders(mbox.as_bytes());
    assert_eq!(
        found,
        [
            Sender {
                from: some("one.example"),
                ..Sender::default()
            },
            Sender {
                from: None,
                unsubscribe: vec!["two.example".into()],
                bulk: true,
            },
        ]
    );
    assert_eq!(skipped, Skipped::default());
}

#[test]
fn a_from_address_yields_only_its_domain() {
    for (value, domain) in [
        ("Pat <p@One.Example.>", some("one.example")),
        ("\"a@b.example, x\" <p@one.example>", some("one.example")),
        ("\"q\\\"@x.example\" <p@one.example>", some("one.example")),
        ("(c@d.example) p@one.example", some("one.example")),
        (
            "(nested (x@y.example) z) p@one.example",
            some("one.example"),
        ),
        ("(a \\) b@c.example) p@one.example", some("one.example")),
        ("p@one.example, q@two.example", some("one.example")),
        ("Pat <p@one.example", some("one.example")),
        ("Pat <p@one.example> (x@other.example)", some("one.example")),
        ("undisclosed-recipients:;", None),
        ("Pat <p@[192.0.2.1]>", None),
        ("Pat", None),
        ("p@localhost", None),
    ] {
        assert_eq!(from_domain(value), domain, "{value}");
    }
}

#[test]
fn unsubscribe_addresses_yield_their_domains() {
    let value = "<mailto:u@one.example?subject=x>, <https://two.example/u>, \
                 <http://three.example>, <ftp://four.example/>, <MAILTO:x@Five.Example>, \
                 <https://user@six.example:443/x#y>, <m>, <>, <https://[2001:db8::1]/>, \
                 https://seven.example/";
    assert_eq!(
        unsubscribe_domains(value),
        [
            "one.example",
            "two.example",
            "three.example",
            "five.example",
            "six.example"
        ]
    );
}

#[test]
fn malformed_header_lines_are_skipped_and_counted() {
    let mbox = format!(
        "{SEP} a continuation with nothing before it\nnot a header\n: no name\nbad name: x\n\
         From: p@one.example\n"
    );
    let (found, skipped) = senders(mbox.as_bytes());
    assert_eq!(found[0].from, some("one.example"));
    assert_eq!(
        skipped,
        Skipped {
            long: 0,
            malformed: 4
        }
    );
}

#[test]
fn binary_bytes_in_a_header_block_are_skipped_and_counted() {
    let mut mbox = SEP.as_bytes().to_vec();
    mbox.extend_from_slice(b"\x00\x01\xff\xfe garbage\nFrom: \xff\xfe <p@one.example>\n\n\x00\xff");
    let (found, skipped) = senders(&mbox);
    assert_eq!(found[0].from, some("one.example"));
    assert_eq!(skipped.malformed, 1);
}

#[test]
fn input_that_is_not_an_mbox_fails_cleanly() {
    for input in [
        &b"\x89PNG\r\n\x1a\n\x00\x00"[..],
        b"Subject: no separator\n\nbody\n",
        b"\n\nFrom: p@one.example\n",
        b"From without a time\n",
    ] {
        let result = read(input, |_| panic!("no message in {input:?}"));
        assert_eq!(
            result,
            Err("not an mbox file: it does not start with a `From ` line".to_owned())
        );
    }
    for empty in [&b""[..], b"\n\r\n\n"] {
        assert_eq!(senders(empty), (Vec::new(), Skipped::default()));
    }
}

#[test]
fn a_header_over_the_limit_is_skipped_and_counted() {
    let long_line = format!("X-Long: {}\n", "a".repeat(MAX_LINE));
    let folded = (0..20)
        .map(|_| format!(" {}\n", "b".repeat(1000)))
        .collect::<String>();
    let mbox = format!(
        "{SEP}{long_line} still part of the long header\nList-Unsubscribe: <mailto:x@one.example>\n\
         {folded}From: p@one.example\n"
    );
    let (found, skipped) = senders(mbox.as_bytes());
    assert_eq!(
        found,
        [Sender {
            from: some("one.example"),
            ..Sender::default()
        }]
    );
    assert_eq!(
        skipped,
        Skipped {
            long: 2,
            malformed: 0
        }
    );
}

#[test]
fn a_long_line_at_the_end_of_the_input_is_passed_over() {
    let mbox = format!(
        "{SEP}From: p@one.example\nX-Long: {}",
        "y".repeat(MAX_LINE + 10)
    );
    let (found, skipped) = senders(mbox.as_bytes());
    assert_eq!(found[0].from, some("one.example"));
    assert_eq!(skipped.long, 1);
}

/// A line far longer than the limit is passed over a buffer at a time: what is kept of it
/// stays near [`MAX_LINE`], so memory does not grow with the line or the file.
#[test]
fn a_huge_line_is_passed_over_without_being_held() {
    let huge = std::io::repeat(b'x').take(64 << 20);
    let mut reader = BufReader::new(huge.chain(&b"\nnext\r\n"[..]));
    let mut line = Vec::new();
    assert_eq!(next_line(&mut reader, &mut line).unwrap(), Some(true));
    assert_eq!(line.len(), MAX_LINE + 1);
    assert!(line.capacity() <= 4 * MAX_LINE, "{}", line.capacity());
    assert_eq!(next_line(&mut reader, &mut line).unwrap(), Some(false));
    assert_eq!(line, b"next");
    assert_eq!(next_line(&mut reader, &mut line).unwrap(), None);
}

#[test]
fn a_read_error_fails_cleanly() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("the disk went away"))
        }
    }
    let result = read(BufReader::new(Broken), |_| {});
    assert_eq!(result, Err("the disk went away".to_owned()));
}
