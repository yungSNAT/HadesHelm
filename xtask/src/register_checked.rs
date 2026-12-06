// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! The README's 2 register check badges, published with the project site: the UTC day the
//! form check and the evidence check each last ran to the end on `main`.

use std::path::Path;
use std::process::ExitCode;

use jiff::Timestamp;
use jiff::tz::TimeZone;

const FORMS: &str = include_str!("../../site/forms-checked.svg.in");
const EVIDENCE: &str = include_str!("../../site/evidence-checked.svg.in");
const PLACEHOLDER: &str = "YYYY-MM-DD";
/// Shown for a check with no successful run, or one whose last run could not be read.
const UNKNOWN: &str = "not known";

/// The UTC day of `time`, an RFC 3339 timestamp; `None` for anything else, so markup,
/// newlines, bare dates, impossible dates and API error text never reach a badge.
pub fn day(time: &str) -> Option<String> {
    let time: Timestamp = time.parse().ok()?;
    Some(TimeZone::UTC.to_datetime(time).date().to_string())
}

/// `template` with `day` in place of every placeholder.
pub fn badge(template: &str, day: &str) -> String {
    template.replace(PLACEHOLDER, day)
}

/// Writes `forms-checked.svg` and `evidence-checked.svg` to `dir`. A run time that is not a
/// timestamp gives that badge 'not known' and a warning, never a failure, so a missing run
/// cannot stop the site deploying; only a file that cannot be written fails.
pub fn run(form: &str, drift: &str, dir: &Path) -> ExitCode {
    for (check, time, template) in [("forms", form, FORMS), ("evidence", drift, EVIDENCE)] {
        let day = day(time).unwrap_or_else(|| {
            eprintln!(
                "warning: the {check} check's last run time {time:?} is not a timestamp, \
                 so its badge shows {UNKNOWN}"
            );
            UNKNOWN.to_owned()
        });
        let out = dir.join(format!("{check}-checked.svg"));
        if let Err(e) = std::fs::write(&out, badge(template, &day)) {
            eprintln!("error: cannot write {}: {e}", out.display());
            return ExitCode::FAILURE;
        }
        println!("{check} last checked {day}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_the_utc_day_of_a_timestamp_with_an_offset() {
        assert_eq!(day("2026-12-01T21:11:20Z"), Some("2026-12-01".to_owned()));
        // 09:00 on 2 December in Sydney is 22:00 on 1 December UTC.
        assert_eq!(
            day("2026-12-02T09:00:00+11:00"),
            Some("2026-12-01".to_owned())
        );
    }

    #[test]
    fn has_no_day_for_anything_but_a_timestamp() {
        for bad in [
            "",
            "2026-12-01\"/><script>alert(1)</script>",
            "2026-12-01T21:11:20Z\"/><script>",
            "2026-12-01T21:11:20Z\n2026-12-09T00:00:00Z",
            "2026-12-01",
            "2026-13-01T00:00:00Z",
            "{\"message\":\"Bad credentials\"}",
        ] {
            assert_eq!(day(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn each_badge_says_which_check_last_ran_and_never_verified() {
        for (template, label) in [
            (FORMS, "forms last checked"),
            (EVIDENCE, "evidence last checked"),
        ] {
            assert_eq!(template.matches(PLACEHOLDER).count(), 5);
            for shown in ["2026-12-01", UNKNOWN] {
                let svg = badge(template, shown);
                assert!(svg.contains(&format!("aria-label=\"{label}: {shown}\"")));
                assert!(svg.contains(&format!("<title>{label}: {shown}</title>")));
                assert!(svg.contains(&format!(">{shown}</text>")));
                assert!(!svg.contains(PLACEHOLDER));
                assert!(!svg.contains("verified") && !svg.contains("register checked"));
            }
        }
    }
}
