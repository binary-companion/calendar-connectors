# Security policy

## Reporting a vulnerability
Please report vulnerabilities privately using GitHub's "Report a vulnerability" button on the
[Security tab](https://github.com/binary-companion/calendar-connectors/security/advisories/new) (private advisories).
If you cannot use GitHub, email [sobryan@binarycompanion.com](mailto:sobryan@binarycompanion.com).
Do not open a public issue for security problems. You can expect an acknowledgement within a few days.

## In scope
- Handling of calendar data (events, attendees, locations, notes), including anything written to logs or disk
- OAuth sign-in and token refresh, and the handling of credentials for calendar sources
- The release process and build scripts in this repository

## Supported versions
Only the latest release receives security fixes. See [SUPPORT.md](SUPPORT.md) for
the support period and scope.

## Public advisories
Confirmed vulnerabilities are published as GitHub Security Advisories and listed in
[docs/security-advisories.md](docs/security-advisories.md). Non-exploitable
scanner findings are recorded under [docs/vex.md](docs/vex.md).

## Additional policies
- [GOVERNANCE.md](GOVERNANCE.md): roles and collaborator permission review.
- [docs/secrets-management.md](docs/secrets-management.md): secret handling and rotation.
- [docs/vulnerability-management.md](docs/vulnerability-management.md): SCA and SAST thresholds.
- [docs/release-verification.md](docs/release-verification.md): verifying release files.

## Bounty
calendar-connectors is a volunteer project; there is no bug bounty.
