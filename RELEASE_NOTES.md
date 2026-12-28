# v0.6.3

HadesHelm now keeps the last readable manifest if saving a draft would take the file over 5 MiB. It reports the limit and leaves your saved work intact (#287).

## Changes since v0.6.2

- Corrected 4 privacy contacts, updated source links and retired 2 register entries (#288, #289).
- Reused postal PDFs and indexed font, validation and domain lookups (#272, #275).
- Escaped control characters in folder names and names you enter before displaying them in terminal messages (#284).

# v0.6.2

HadesHelm v0.6.2, dated 25 December 2026, hardens terminal escaping, manifest read limits, streaming bundle hashing and `xtask` fetch guards, pins Criminal Code compilation C2026C00550 and improves mobile and keyboard accessibility on the static site. It still makes no network connections.

## Changes since v0.6.1

- Security and CLI hardening (`#267`, `#268`, `#269`): shares terminal control-character escaping across core, audit, bundle and CLI outputs; uses a private Unix test directory; caps manifest reads, stream-hashes bundles and guards `xtask` fetches.
- Statutory pin and documentation (`#263`): pins Criminal Code compilation C2026C00550 (in force from 6 December 2026) and documents v0.6.1 downloads.
- Site accessibility (`#264`): improves mobile layout and keyboard navigation on the static site.
- CI and dependencies (`#258`, `#262`, `#265`, `#270`, `#271`, `#273`, `#274`): refreshes Rust dependencies and pinned workflow actions, restores native provider and mutation badges, shards PR mutation testing dynamically, caches Rust dependencies across workflows and speeds up Windows linkage checks.

# v0.6.1

HadesHelm v0.6.1, dated 22 December 2026, completes primary-source check-form verification across all 58 web-form and `manual_check` entries in the 123-organisation Australian register, adding verified `identity_document` policies and `unconfirmed_form_fields` warnings for `hadeshelm registry check-form`. It still makes no network connections.

## Changes since v0.6.0

- Complete web-form and identity-document verification (`#255`, `#256`): verified 62 register entries (including all 58 web-form and `manual_check` entries) directly from each organisation's own public privacy policies and live forms on 22 December 2026. Sets `identity_document = "conditional"` on 10 organisations whose own pages state an identity document may be requested (`equifax-au`, `experian-au`, `equifax-marketing-au`, `amazon-au`, `ebay-au`, `medibank-au`, `liveramp-au`, `locate-family-au`, `adecco-au` and `jb-hi-fi-au`), sets exact `unconfirmed_form_fields` on 38 partially confirmed, login-gated, JS-rendered or redirected forms, and records primary-source verification evidence for all 62 checked entries in `docs/provenance.md`.

# v0.6.0

HadesHelm v0.6.0, dated 22 December 2026, adds `check --reply` to flag common Australian privacy refusal excuses and demands in a saved business reply offline, and completes verified `discover` sender domains across all 123 register entries. It still makes no network connections.

## Changes since v0.5.0

- Offline reply excuse review (`#252`): `hadeshelm check --reply` reads a saved business reply offline and flags 6 Australian Privacy Act and Spam Regulations refusal patterns (identity document demands, access or correction fees, mandatory forms or reasons, small business exemption claims, overseas or outside-jurisdiction refusals and not-direct-marketing claims) with exact statutory citations and next steps, with `--json` output and zero personal data stored. Also adds `xtask law-check` and a weekly workflow that fails when `legislation.gov.au` registers a newer Privacy Act compilation.
- Full `discover` domain coverage (`#251`): adds verified `sender_domains` for the remaining 9 register entries so all 123 register entries resolve domains in `hadeshelm discover`, along with 25 ambiguous-header tests.
- Law, evidence and form-check hardening (`#246`, `#248`, `#249`): updates the December 2026 Privacy Act status and Woolworths evidence, limits `xtask` form-check redirects whilst refusing non-public hosts, and pins HTML choice-scan boundaries.
- CI and documentation (`#245`, `#247`): adds per-PR Rust mutation testing and documents v0.5.0 downloads.

# v0.5.0

HadesHelm v0.5.0, dated 20 December 2026, adds `discover`, which reads the headers of a mailbox file you save and lists the register entries whose domains sent you mail. It still makes no network connections.

## Changes since v0.4.0

- Register entries in a saved mailbox (`#243`): `hadeshelm discover --mbox <file>` reads an mbox file offline and uses only the `From` and `List-Unsubscribe` headers of each message, keeping their domains and counts. It prints the register entries whose own domains match, with how many messages matched each and a `hadeshelm plan --entry ...` line to preview requests to them, then up to 25 bulk senders that match no entry, by domain; `--json` lists every one kept. It never shows a subject, body, recipient, sender name or the part of an address before the `@`. An entry is matched only when its own domain can be told from its record, which 114 of the 123 entries allow today; `hadeshelm registry list --query` finds the others by name. A match rests on the sender's domain alone, and anyone can forge a `From` header. It keeps only the first 4 unsubscribe domains of a message and at most 10,000 bulk sender domains. It opens the file read-only, writes nothing, makes no network request and never sends anything.
- Documentation (`#241`, `#242`): show the v0.4.0 downloads and add a directory listing badge to the README.
- CI (`#240`): pin the coverage import workflow to a fixed commit.

# v0.4.0

HadesHelm v0.4.0, dated 20 December 2026, makes `registry check-form` warn when a business asks for an identity document or lists form fields nobody has confirmed. It still makes no network connections.

## Changes since v0.3.1

- Identity document and unconfirmed field warnings (`#238`): `hadeshelm registry check-form` now prints a `warning:` line when the register says a business `always` asks for an identity document before it acts on a request, even if the form shows no upload, or may ask for one in some cases (`conditional`). It also warns when an entry lists `unconfirmed_form_fields`, the identity fields nobody has confirmed the live form still asks for, and names each one. With `--json`, the warnings are in the entry's `warnings`. The register check now rejects an `unconfirmed_form_fields` field that is listed twice, is not in `identity_fields` or is on an entry with no web form or `manual_check` page.
- Documentation (`#230`, `#236`, `#237`): show the v0.3.1 downloads, add the OpenSSF Best Practices badge and use the Scorecard badge mirror in the README.
- Dependencies and CI (`#231`, `#232`, `#233`, `#234`, `#235`): update `known-folders` to 1.4.2 whilst keeping the Windows release imports, refresh the application and fuzz lockfiles and pinned CI actions, use prebuilt tools for lockfile audits and fuzzing, limit CodeRabbit and Qodo auto-reviews to ready pull requests and verify measured coverage for SonarCloud.

# v0.3.1

HadesHelm v0.3.1 writes state file replacements through to disk on Windows, adds a fictional-data demo page to the site and hardens CI with tokenless fork coverage and a fail-closed docs-only gate. It still makes no network connections.

## Fixes and maintenance since v0.3.0

- Windows state durability (`#223`): share the atomic replace helper so `state.age` uses write-through renames on Windows whilst keeping the fallback for files held open by another program and handling volumes without canonical paths.
- Site and documentation (`#224`, `#227`): add a fictional-data demo page aligned with the CLI commands, levers and OAIC guide, and add the `deps.rs` dependency status badge to the README.
- CI and coverage (`#225`, `#226`, `#228`): add tokenless `codecov-fork` uploads for public fork pull requests, run macOS Rust checks on `main` pushes and manual runs only and add a fail-closed docs-only CI gate with trusted base-branch classification, committed regression tests and Codecov `empty-upload`.

# v0.3.0

HadesHelm v0.3.0 reads saved web forms more carefully, finds a business by its ABN and handles a busy or damaged tracker file more predictably. It still makes no network connections.

## New since v0.2.0

- Search by ABN: `hadeshelm registry list --query` accepts a full Australian Business Number, with or without spaces.
- Saved forms, clearer warnings: the check now counts fields with no label text, treats labels made only of spaces or zero-width characters as blank, and warns when a choice, a group prompt or text linked by `aria-labelledby` or `aria-describedby` mentions a password or ID.
- Saved forms, fewer misreadings: uploads are told apart from identity prompts, fallback menus are recognised, a hidden field no longer appears after a stray list end, the field after a stray quote is kept, a quoted example is not counted as a frame and the output explains what the frame count means.
- Tracker and drafts: `status --json` keeps the same 4 keys when the state cannot be read, and replacing the draft manifest retries when another program briefly holds the file.
- Guides: checking a Windows download and previewing a plan in PowerShell, tracking and correcting part of a reply, checking a separate tracker backup without overwriting an earlier copy, Homebrew installation and what the macOS download checks show.
- Maintenance: `jiff` 1.1.0 and `sha2` 0.11.3, and a third fuzz target that reads saved form pages.

# v0.2.0

HadesHelm v0.2.0 expands the clean-room verified Australian registry from 89 to 123 organisations, groups repeated check-form fields and reports `next_chase_at` in `status`, and updates release packaging to `release-policy v0.12.1`.

## New since v0.1.0

- Expanded Australian registry: added verified utility, superannuation, health, retail and breach entries (89 -> 123 organisations) and refreshed 24 verified evidence hashes.
- Improved tracking and checklists: grouped repeated check-form fields and reported `next_chase_at` in `hadeshelm status`.
- Security and release maintenance: updated `serde_json` to `>=1.0.157`, `serde` to `1.0.230`, `taiki-e/install-action` to `v2.90.14` and `ryanduguid/release-policy` to `v0.12.1` (`c86cd15102fb`).

# v0.1.0

The first release of `hadeshelm`, which prepares Australian Privacy Act requests to data brokers, recruiters and other businesses for you to send from your own mailbox. It makes no network connections.

- Executables for Linux (x86_64 and arm64, statically linked), macOS (x86_64 and arm64) and Windows (x86_64 and arm64), so installing needs no Rust toolchain.
- Check a download before running it: compare it with `SHA256SUMS` and verify its signed build provenance with `gh attestation verify`.
