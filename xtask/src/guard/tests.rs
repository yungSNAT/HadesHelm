use super::*;
use crate::tests::{loopback_agent, serve_body, there};
use crate::{Check, Dns, get_form};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// Answers `count` requests with a redirect to `location`; returns its URL.
fn redirect_to(location: &str, count: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let reply = format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\
         Connection: close\r\n\r\n"
    );
    std::thread::spawn(move || {
        for mut stream in listener.incoming().take(count).map(Result::unwrap) {
            for line in BufReader::new(&mut stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    url
}

#[test]
fn private_and_special_addresses_are_not_public() {
    for text in [
        "127.0.0.1",
        "127.255.255.255",
        "10.0.0.1",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "0.0.0.1",
        "100.64.0.1",
        "100.127.255.255",
        "198.18.0.1",
        "192.0.2.1",
        "224.0.0.1",
        "255.255.255.255",
        "ff02::1",
        "2001:db8::1",
        "2001:2::1",
        "3fff::1",
        "::ffff:100.64.0.1",
        "::ffff:224.0.0.1",
        "::1",
        "::",
        "fe80::1",
        "fc00::1",
        "fd12:3456::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
    ] {
        assert!(!is_public(ip(text)), "{text} should be refused");
    }
}

#[test]
fn addresses_beside_the_private_ranges_are_public() {
    for text in [
        "8.8.8.8",
        "100.63.255.255",
        "100.128.0.0",
        "172.15.255.255",
        "172.32.0.0",
        "169.253.255.255",
        "11.0.0.1",
        "2606:4700:4700::1111",
        "::ffff:8.8.8.8",
    ] {
        assert!(is_public(ip(text)), "{text} should be allowed");
    }
}

#[test]
fn a_url_with_a_non_public_literal_host_is_refused() {
    for url in [
        "http://127.0.0.1/form",
        "https://10.0.0.1:8443/form",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/form",
        "http://[::1]:8080/",
        "http://0.0.0.0/",
        "http://[fe80::1]/",
    ] {
        let err = check_literal_host(url).unwrap_err();
        assert!(err.contains("not a public address"), "{url}: {err}");
    }
}

#[test]
fn a_public_url_is_accepted() {
    for url in [
        "https://example.com.au/form",
        "http://8.8.8.8/form",
        "https://[2606:4700:4700::1111]/",
        "https://example.com.au:8443/a?b=c",
    ] {
        assert_eq!(check_literal_host(url), Ok(()), "{url}");
    }
    assert!(check_literal_host("not a url").is_err());
    assert!(check_literal_host("").is_err());
}

#[test]
fn a_redirect_to_the_same_host_is_followed() {
    let from = "https://example.com.au/a/form";
    for (location, want) in [
        (
            "https://example.com.au/other",
            "https://example.com.au/other",
        ),
        ("HTTPS://EXAMPLE.com.au/x", "HTTPS://EXAMPLE.com.au/x"),
        ("/login", "https://example.com.au/login"),
        ("next", "https://example.com.au/a/next"),
        ("?page=2", "https://example.com.au/a/form?page=2"),
        (
            "?next=https://example.org",
            "https://example.com.au/a/form?next=https://example.org",
        ),
        (
            "next?time=10:15",
            "https://example.com.au/a/next?time=10:15",
        ),
        ("../next", "https://example.com.au/next"),
        ("next#section", "https://example.com.au/a/next"),
        ("./x/../y?q=../z", "https://example.com.au/a/y?q=../z"),
        ("/x/..", "https://example.com.au/"),
        ("../a//b/.", "https://example.com.au/a//b/"),
        ("//example.com.au/y", "https://example.com.au/y"),
        ("http://example.com.au/y", "http://example.com.au/y"),
    ] {
        assert_eq!(redirect_target(from, location).as_deref(), Ok(want));
    }
}

#[test]
fn a_redirect_to_another_host_is_refused() {
    let from = "https://example.com.au/form";
    for location in [
        "https://other.example/form",
        "//other.example/form",
        "https://example.com.au.other.example/",
        "https://example.com.au@other.example/",
        "http://127.0.0.1/",
        "http://[::1]/",
        "ftp://example.com.au/file",
        "mailto:a@example.com.au",
        "#section",
        "",
    ] {
        assert!(redirect_target(from, location).is_err(), "{location}");
    }
    assert!(redirect_target("not a url", "/x").is_err());
    let error = redirect_target(from, "/bad path").unwrap_err();
    assert!(error.starts_with("redirect to a bad URL:"));
}

#[test]
fn get_form_refuses_a_redirect_to_another_host() {
    let url = redirect_to("http://localhost:9/elsewhere", 1);
    let got = get_form(&loopback_agent(), &there, &url);
    match got {
        Err(Check::Inconclusive(why)) => assert!(why.contains("another host"), "{why}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn get_form_gives_up_after_the_redirect_limit() {
    let url = redirect_to("/", MAX_REDIRECTS as usize + 1);
    let got = get_form(&loopback_agent(), &there, &url);
    match got {
        Err(Check::Inconclusive(why)) => assert_eq!(why, "too many redirects"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn get_form_reads_a_redirect_without_a_location_as_inconclusive() {
    let url = serve_body("302 Found", "text/plain", "");
    let got = get_form(&loopback_agent(), &there, &url);
    assert!(matches!(got, Err(Check::Inconclusive(_))), "{got:?}");
}

#[test]
fn the_form_agent_will_not_connect_to_loopback() {
    let url = serve_body("200 OK", "text/plain", "hello");
    let agent = form_agent(Duration::from_secs(5));
    match get_form(&agent, &there, &url) {
        Err(Check::Inconclusive(why)) => assert!(why.contains("not a public address"), "{why}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_policy_refusal_is_inconclusive_even_with_negative_dns() {
    let agent = form_agent(Duration::from_secs(5));
    assert!(agent.config().proxy().is_none());
    let gone = |_: &str, _: &str| Ok(Dns::NoSuchName);
    let got = get_form(&agent, &gone, "http://127.0.0.1/");
    assert!(matches!(got, Err(Check::Inconclusive(_))), "{got:?}");
}

fn resolve(url: &str) -> Result<ResolvedSocketAddrs, Error> {
    let resolver = PublicResolver(DefaultResolver::default());
    let config = Agent::config_builder().build();
    resolver.resolve(&url.parse().unwrap(), &config, NextTimeout::default())
}

#[test]
fn the_resolver_passes_a_public_address() {
    let addrs = resolve("http://8.8.8.8/").unwrap();
    assert_eq!(addrs.len(), 1);
    assert_eq!(addrs[0].ip(), ip("8.8.8.8"));
}

#[test]
fn the_resolver_refuses_a_name_that_resolves_to_a_loopback_address() {
    let err = resolve("http://localhost/").unwrap_err().to_string();
    assert!(err.contains("localhost resolves to"), "{err}");
    assert!(err.contains("not a public address"), "{err}");
}
