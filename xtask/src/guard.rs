// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! Limits on the weekly form check's requests: a few same-host redirects, and no
//! connection to a loopback, private, link-local or unspecified address.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Error};

/// Redirects the form check follows from one URL.
pub(crate) const MAX_REDIRECTS: u32 = 3;

/// Whether `ip` is an address the form check may connect to.
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => public_v4(v4),
            None => public_v6(v6),
        },
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_documentation()
        || matches!(
            ip.octets(),
            [0 | 224..=255, ..] // This network, multicast and reserved.
            | [100, 64..=127, ..] // Shared address space.
            | [192, 0, 0, _] | [192, 88, 99, _] // Protocol assignments and relay anycast.
            | [198, 18..=19, ..] // Benchmarking.
        ))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    // Only global unicast destinations, excluding documentation and transition prefixes.
    let [first, second, ..] = ip.segments();
    (0x2000..=0x3fff).contains(&first)
        && !matches!(
            (first, second),
            (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
        )
}

/// Refuse a URL whose host is a literal address that is not public. A name passes here;
/// the resolver checks what it resolves to.
pub(crate) fn check_literal_host(url: &str) -> Result<(), String> {
    let uri = url
        .parse::<ureq::http::Uri>()
        .map_err(|e| format!("not a URL: {e}"))?;
    let host = uri.host().unwrap_or_default();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>() {
        Ok(ip) if !is_public(ip) => Err(format!("refused: {host} is not a public address")),
        _ => Ok(()),
    }
}

/// The URL a redirect from `current` to `location` leads to, or why it is refused: it must
/// be http or https and name the same host as `current`.
pub(crate) fn redirect_target(current: &str, location: &str) -> Result<String, String> {
    let from = current
        .parse::<ureq::http::Uri>()
        .map_err(|e| format!("not a URL: {e}"))?;
    let (scheme, authority) = (
        from.scheme_str().unwrap_or("https"),
        from.authority().map_or("", |a| a.as_str()),
    );
    // Fragments are never sent in an HTTP request. A fragment alone has no new target.
    let location = location
        .split_once('#')
        .map_or(location, |(target, _)| target);
    let next = if location.is_empty() {
        return Err("redirect with an empty Location".to_owned());
    } else if location.starts_with("//") {
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        format!("{scheme}://{authority}{location}")
    } else if location.starts_with('?') {
        format!("{scheme}://{authority}{}{location}", from.path())
    } else if location
        .split(['/', '?'])
        .next()
        .is_some_and(|first| first.contains(':'))
    {
        location.to_owned()
    } else {
        let dir = from.path().rsplit_once('/').map_or("", |(dir, _)| dir);
        format!("{scheme}://{authority}{dir}/{location}")
    };
    let to = next
        .parse::<ureq::http::Uri>()
        .map_err(|e| format!("redirect to a bad URL: {e}"))?;
    let Some(scheme @ ("http" | "https")) = to.scheme_str() else {
        return Err(format!("redirect to {next}, which is not http or https"));
    };
    let authority = to
        .authority()
        .filter(|a| {
            from.host()
                .is_some_and(|h| h.eq_ignore_ascii_case(a.host()))
        })
        .ok_or_else(|| format!("redirect to another host: {next}"))?;
    // Remove literal dot segments without changing repeated slashes or the query.
    let path = to.path();
    if !path.split('/').any(|part| matches!(part, "." | "..")) {
        return Ok(next);
    }
    let mut parts = Vec::new();
    for part in path.split('/').skip(1) {
        match part {
            "." => (),
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if path.ends_with("/.") || path.ends_with("/..") {
        parts.push("");
    }
    let query = to.query().map_or(String::new(), |q| format!("?{q}"));
    Ok(format!("{scheme}://{authority}/{}{query}", parts.join("/")))
}

/// The system resolver, refusing a host with any non-public address.
#[derive(Debug)]
struct PublicResolver(DefaultResolver);

impl Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        check_literal_host(&uri.to_string()).map_err(|e| Error::Other(e.into()))?;
        let addrs = self.0.resolve(uri, config, timeout)?;
        if let Some(bad) = addrs.iter().find(|a| !is_public(a.ip())) {
            let host = uri.host().unwrap_or_default();
            return Err(Error::Other(
                format!(
                    "refused: {host} resolves to {}, not a public address",
                    bad.ip()
                )
                .into(),
            ));
        }
        Ok(addrs)
    }
}

/// An agent for the form check: at most `MAX_REDIRECTS` redirects (`get_form` also keeps them
/// on one host). Disable proxy resolution so every target goes through the address check.
pub(crate) fn form_agent(timeout: Duration) -> Agent {
    let config = Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(timeout))
        .max_redirects(MAX_REDIRECTS)
        .build();
    Agent::with_parts(
        config,
        DefaultConnector::new(),
        PublicResolver(DefaultResolver::default()),
    )
}

#[cfg(test)]
mod tests;
