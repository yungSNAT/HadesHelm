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
    !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified())
}

fn public_v6(ip: Ipv6Addr) -> bool {
    !(ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local() || ip.is_unicast_link_local())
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
    let next = if location.is_empty() {
        return Err("redirect with an empty Location".to_owned());
    } else if location.starts_with("//") {
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        format!("{scheme}://{authority}{location}")
    } else if location
        .split('/')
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
    if !matches!(to.scheme_str(), Some("http" | "https")) {
        return Err(format!("redirect to {next}, which is not http or https"));
    }
    let same = match (from.host(), to.host()) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        _ => false,
    };
    if same {
        Ok(next)
    } else {
        Err(format!("redirect to another host: {next}"))
    }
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
/// on one host), and no connection to a non-public address. A proxy set in the environment
/// is still used, and then the proxy, not this agent, resolves the target.
pub(crate) fn form_agent(timeout: Duration) -> Agent {
    let config = Agent::config_builder()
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
