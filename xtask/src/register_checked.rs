// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! The README's 'register checked' badge, published with the project site: the UTC day of
//! the later of the last successful form check and evidence check on `main`.

use std::path::Path;
use std::process::ExitCode;

use jiff::Timestamp;
use jiff::tz::TimeZone;

const TEMPLATE: &str = include_str!("../../site/register-checked.svg.in");
const PLACEHOLDER: &str = "YYYY-MM-DD";

/// The UTC day of the later of `form` and `drift`, each an RFC 3339 timestamp or empty for
/// a check with no successful run.
pub fn day(form: &str, drift: &str) -> Result<String, String> {
    let mut later = None;
    for time in [form, drift].into_iter().filter(|t| !t.is_empty()) {
        let time: Timestamp = time
            .parse()
            .map_err(|_| format!("{time:?} is not a timestamp such as 2026-12-01T21:11:20Z"))?;
        later = later.max(Some(time));
    }
    later
        .map(|t| TimeZone::UTC.to_datetime(t).date().to_string())
        .ok_or_else(|| "no successful register check run was found".to_owned())
}

/// The badge for `day`.
pub fn badge(day: &str) -> String {
    TEMPLATE.replace(PLACEHOLDER, day)
}

pub fn run(form: &str, drift: &str, out: &Path) -> ExitCode {
    let written = day(form, drift).and_then(|day| {
        std::fs::write(out, badge(&day))
            .map(|()| day)
            .map_err(|e| format!("cannot write {}: {e}", out.display()))
    });
    match written {
        Ok(day) => {
            println!("register checked {day}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_later_of_two_runs() {
        assert_eq!(
            day("2026-12-03T04:04:52Z", "2026-12-01T21:11:20Z"),
            Ok("2026-12-03".to_owned())
        );
        assert_eq!(
            day("2026-11-25T14:43:52Z", "2026-12-01T21:11:20Z"),
            Ok("2026-12-01".to_owned())
        );
    }

    #[test]
    fn takes_the_only_run_when_one_check_has_none() {
        assert_eq!(day("", "2026-12-01T21:11:20Z"), Ok("2026-12-01".to_owned()));
        assert_eq!(day("2026-11-25T14:43:52Z", ""), Ok("2026-11-25".to_owned()));
    }

    #[test]
    fn fails_when_neither_check_has_a_run() {
        assert_eq!(
            day("", ""),
            Err("no successful register check run was found".to_owned())
        );
    }

    #[test]
    fn gives_the_utc_day_of_a_timestamp_with_an_offset() {
        // 09:00 on 2 December in Sydney is 22:00 on 1 December UTC.
        assert_eq!(
            day("2026-12-02T09:00:00+11:00", ""),
            Ok("2026-12-01".to_owned())
        );
        assert_eq!(
            day("2026-12-01T23:30:00-01:00", "2026-12-02T00:10:00Z"),
            Ok("2026-12-02".to_owned())
        );
    }

    #[test]
    fn refuses_anything_but_a_timestamp() {
        for bad in [
            "2026-12-01\"/><script>alert(1)</script>",
            "2026-12-01T21:11:20Z\"/><script>",
            "2026-12-01T21:11:20Z\n2026-12-09T00:00:00Z",
            "2026-12-01",
            "2026-13-01T00:00:00Z",
            "yesterday",
        ] {
            let error = day(bad, "2026-12-01T21:11:20Z").unwrap_err();
            assert!(error.contains("is not a timestamp"), "{bad:?}: {error}");
        }
    }

    #[test]
    fn badge_holds_the_day_in_its_title_and_label_and_no_placeholder() {
        assert_eq!(TEMPLATE.matches(PLACEHOLDER).count(), 5);
        let svg = badge("2026-12-01");
        assert!(svg.contains("aria-label=\"register checked: 2026-12-01\""));
        assert!(svg.contains("<title>register checked: 2026-12-01</title>"));
        assert!(svg.contains(">2026-12-01</text>"));
        assert_eq!(svg.matches("2026-12-01").count(), 5);
        assert!(!svg.contains(PLACEHOLDER));
        assert_eq!(svg.len(), TEMPLATE.len());
    }
}
