This branch is the retired Swift implementation (1.x). The library is Rust on `main` from 2.0.0.

# calendar-connectors

A portable Swift library that reads and writes calendars through Google, Microsoft Graph, CalDAV (including iCloud) and iCalendar links, with one event model and no third-party dependencies. It builds and passes its tests on macOS, Linux, Windows x64 and Windows ARM64 (all four run in CI).

## Products

`CalendarCore` (model, connector and source protocols, stores, recurrence), `CalendarOAuth` (PKCE and refresh), `GoogleCalendar`, `MicrosoftCalendar`, `ICalendar`, `CalDAVCalendar`, `ICalSubscription`, `CalendarTestSupport`.

## Use

```swift
.package(url: "https://github.com/binary-companion/calendar-connectors", from: "1.0.0")
```

The host supplies what is platform specific by implementing the library's seams: `CredentialStore` (secure storage), `SHA256Hashing`, and the OAuth redirect interaction (browser or sign-in sheet). The contract is [docs/api.md](docs/api.md). [TimeTug](https://github.com/binary-companion/timetug) is the reference host: its `CalendarApple` package implements the seams with Keychain, CryptoKit and a loopback listener.

## Releases

Merging to `1.x` (the retired Swift line; `main` holds the Rust library from 2.0.0) releases nothing. An emergency 1.x release is made on purpose: dispatch `Release` on the `1.x` ref through `workflow_dispatch` and type exactly `release 1.x` in the required `confirm` input. Any other value fails before a tag is created. The `semver:major`, `semver:minor` or `semver:patch` labels of the pull requests merged since the latest tag choose the bump (the highest wins); patch is the default. An optional `version` input (`X.Y.Z`) recovers a release; a version lower than the latest tag is refused. Published tags are immutable. No dependent is notified: the `timetug`/`timetug-shared` pin bumps are made by hand.

## License

MIT. See [LICENSE](LICENSE).
