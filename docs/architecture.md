# Architecture

`calendar-connectors` is a Rust workspace that reads and writes calendars through Google Calendar, Microsoft Graph, CalDAV/iCloud and iCalendar subscription links behind one event model. The core crate defines the model and the host seams; provider crates add one protocol each. The library has no HTTP client, credential store, clock, filesystem policy or user interface, so the same crates run on macOS, Linux, Windows, iOS and Android.

## Components and actors

- **Host application.** Implements the seams (`HttpTransport`, `CredentialStore`, `SyncStateStore`, `AuthorizationInteraction`, optional `DiagnosticLog`), builds connector kinds, handles sign-in and stores secrets in the operating system's secret store. The host owns HTTP, TLS, redirects, proxies, credentials, clocks and timers.
- **`calendar-core`.** Defines the event model, connector and source traits, writable-source traits, failure model, recurrence, time types, change monitor and optional in-memory or file-backed stores. It depends on no other crate in the workspace.
- **`calendar-oauth`.** Runs the OAuth 2.0 authorization-code flow with PKCE, refreshes tokens and shares a coalescing access-token cache between concurrent callers.
- **`calendar-ical`.** Parses and serializes iCalendar (RFC 5545), maps `VEVENT`/`VALARM`, reads and writes `VTIMEZONE` data and edits recurring series.
- **Provider crates.** `calendar-google` (Google Calendar REST v3), `calendar-microsoft` (Microsoft Graph v1.0, including the brokered OS token path), `calendar-caldav` (CalDAV/iCloud with sync tokens or ctags) and `calendar-ical-subscription` (read-only `webcal://`/`https://` feeds) export a connector kind and source; all other items stay private.
- **`calendar-test-support`.** Supplies scripted HTTP transport, a manual clock, fake writable and token sources, a diagnostic collector and conformance checks for tests.
- **Calendar providers.** Google, Microsoft and CalDAV servers receive requests through the host transport and return calendar data or errors treated as untrusted input.
- **Platform operating system.** Provides the secret store, browser/redirect handling, system accounts for brokered Microsoft tokens, secure randomness and the network stack through the host.
- **Maintainer and release owner.** Reviews and merges changes, manages access, approves releases and publishes security advisories.
- **Contributor.** Opens issues and pull requests, signs off commits and adds tests and documentation.
- **CI.** Runs the workspace tests, architecture and API checks, compatibility checks, SCA, SAST and release verification on pull requests and the default branch.

## Flow

1. The host implements its seams and registers one or more connector kinds in a `ConnectorRegistry`.
2. `kind.authorize` runs the provider's sign-in flow through `AuthorizationInteraction`, writes secrets to `CredentialStore` and returns a non-secret `Connection` for the host to persist.
3. `kind.make_source` combines the connection, credentials and sync state into an `Arc<dyn CalendarSource>`.
4. `source.calendars()` and `source.events_in(window)` read data. Recurring events are expanded into instances; writes use `WritableCalendarSource` with explicit recurrence scope and notification policy.
5. `source.changes()` and polling checks detect provider changes and report `CalendarChange` values. Changes carry no credentials.
6. Provider crates translate between the shared model and provider wire formats. Parsers return typed errors for malformed input and never panic.

## Trust boundaries and design rules

- **Host to library:** the host supplies all I/O, secrets, time and user interaction. The library opens no connection, reads no environment variable and reads no clock of its own.
- **Library to provider:** provider responses and iCalendar/XML/JSON input are untrusted. Parsers reject malformed data, timestamps are validated, and errors and diagnostics omit tokens, passwords, authorization codes and subscription links.
- **Provider output to host:** events are plain model data. A `SourceFailed` change reports a provider error without discarding the host's last good data.
- **CI and release:** pull requests run without secrets and with read-only tokens. Release jobs use least-privilege permissions, exact-pinned dependencies and pinned actions or checksum-verified tools for signing and SBOM generation.

The workspace forbids unsafe code (`#![forbid(unsafe_code)]`) in every crate. Dependency direction is enforced by `scripts/ci/check-crate-architecture.py`.
