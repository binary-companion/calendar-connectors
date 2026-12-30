# calendar-connectors

[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/binary-companion/calendar-connectors/badge)](https://scorecard.dev/viewer/?uri=github.com/binary-companion/calendar-connectors)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/19023/baseline)](https://www.bestpractices.dev/projects/19023)
[![OSPS Baseline](https://github.com/binary-companion/calendar-connectors/actions/workflows/osps-baseline.yml/badge.svg?branch=main)](https://github.com/binary-companion/calendar-connectors/actions/workflows/osps-baseline.yml)

A portable library that reads and writes calendars through Google, Microsoft Graph, CalDAV (including iCloud) and iCalendar links, with one event model. The stable Rust line releases from `main`: eight crates in a Cargo workspace, with no Swift left. The historical 1.x Swift package is available from its release tags. The Rust crates build and pass their tests on macOS, Linux, Windows x64 and Windows ARM64 (all four run in CI).

## Crates

In `crates/`: `calendar-core` (model, connector and source traits, stores, recurrence), `calendar-oauth` (PKCE and refresh), `calendar-ical`, `calendar-google`, `calendar-microsoft`, `calendar-caldav`, `calendar-ical-subscription`, `calendar-test-support`. The public Rust API reference, with runnable examples, is [docs/api.md](docs/api.md); the host supplies HTTP through the `HttpTransport` trait ([docs/host-http-contract.md](docs/host-http-contract.md)). Every test of the Swift package has a Rust counterpart ([docs/history/rust-port/test-parity.md](docs/history/rust-port/test-parity.md)); the files that 1.x wrote on users' disks ([fixtures/persisted-formats](fixtures/persisted-formats)) and the golden vectors from the Swift code ([vectors](vectors/README.md)) are replayed by the Rust tests.

## Use (Rust)

The crates are not published to a registry. Pin every `calendar-*` dependency to the same published git tag. For stable 2.x, use a tag such as [`2.0.12`](https://github.com/binary-companion/calendar-connectors/tree/2.0.12) and its documentation. For the published 3.0 line, use a stable tag such as [`3.0.4`](https://github.com/binary-companion/calendar-connectors/tree/3.0.4) and the [API reference](docs/api.md) at that tag; this branch's reference and runnable examples describe the current API. Build and test the checkout with `cargo test --workspace --locked` (the toolchain is pinned in `rust-toolchain.toml`). A host implements `HttpTransport`, `CredentialStore`, `SyncStateStore` and the OAuth interaction, then builds a connector kind such as `GoogleConnectorKind::new(...)`.

## Legacy use (Swift package, 1.x tags)

```swift
.package(url: "https://github.com/binary-companion/calendar-connectors", from: "1.0.0")
```

[TimeTug](https://github.com/binary-companion/timetug) is the reference host of the 1.x package: its `CalendarApple` package implements the seams with Keychain, CryptoKit and a loopback listener. The 1.x behaviour contract is [docs/behaviour-contract-1x.md](docs/behaviour-contract-1x.md).

## Releases

Stable releases use `X.Y.Z` tags and GitHub releases from `main`. Ordinary docs-only pushes skip publication. On the normal release path, the highest `semver:*` label among pull requests merged since the latest stable tag chooses the bump (patch by default). Published tags are immutable. After publication the workflow notifies only [`timetug-shared`](https://github.com/binary-companion/timetug-shared) through `library-released`. That dispatch does not publish Shared or either app, and a cross-major Connector adoption in Shared requires a separate reviewed change. The 3.0 line follows the stable `main` path; a new major release requires owner approval.

Historically, Rust prereleases such as `2.0.0-alpha.1` were cut by manual dispatch on `v2`. That separate prerelease path does not notify dependents and is not used for the 3.0 line.

## Documentation and policies

- [docs/architecture.md](docs/architecture.md): components, actors, data flow and trust boundaries.
- [SUPPORT.md](SUPPORT.md): supported versions and how to get help.
- [GOVERNANCE.md](GOVERNANCE.md): roles, responsibilities and access review.
- [CHANGELOG.md](CHANGELOG.md): functional and security changes in each release.
- [SECURITY.md](SECURITY.md) and [docs/security-advisories.md](docs/security-advisories.md): reporting and public advisories.
- [docs/dependency-management.md](docs/dependency-management.md) and [docs/vulnerability-management.md](docs/vulnerability-management.md): dependency and security checks.
- [docs/release-verification.md](docs/release-verification.md): verifying release checksums and signatures.
- [docs/threat-model.md](docs/threat-model.md) and [docs/security-assessment.md](docs/security-assessment.md): security analysis.
- [docs/secrets-management.md](docs/secrets-management.md) and [docs/vex.md](docs/vex.md): secrets policy and VEX records.

## License

MIT. See [LICENSE](LICENSE). The dependencies are all permissively licensed; [docs/licensing.md](docs/licensing.md) says what that means for a product that links the library, including the MPL-2.0 UniFFI that `timetug-shared` adds.
