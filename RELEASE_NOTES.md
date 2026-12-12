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
