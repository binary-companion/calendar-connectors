# Security self-assessment

| Field | Value |
|---|---|
| Project | `calendar-connectors` |
| Assessment date | 2026-12-29 |
| Assessor | Scott O'Bryan, maintainer, Binary Companion LLC |
| Scope | Rust workspace, CI and release workflows in this repository |
| Type | Internal self-assessment; not an independent audit |

## Summary

`calendar-connectors` is a source-only Rust library that reads and writes
calendars through Google, Microsoft Graph, CalDAV and iCalendar subscriptions.
It contains no network client, credential store or UI. Those responsibilities
belong to the host, which supplies them through traits. The assessment reviewed
the design, dependency policy, CI checks, release process, access controls and
documentation.

No open critical or high-severity findings were identified in this
self-assessment. The items below are management actions that remain tracked.

## Reviewed controls

| Area | Assessment |
|---|---|
| Input handling | Parsers for iCalendar, WebDAV XML and provider JSON return errors on invalid input. The workspace forbids unsafe code and denies panicking constructs such as `unwrap` and `expect`. |
| Credentials | The library sends bearer tokens only to the intended provider host and does not log tokens, codes or verifiers. Host obligations are documented in [host-http-contract.md](host-http-contract.md) and [secrets-management.md](secrets-management.md). |
| Dependency security | Exact Cargo pins, committed lockfile, `cargo deny check`, OSV-Scanner and Semgrep run on changes. Thresholds are in [vulnerability-management.md](vulnerability-management.md). |
| Release integrity | Releases come from protected `main`, tags are immutable rules, and new releases publish a Sigstore-signed SHA-256 manifest. Verification steps are in [release-verification.md](release-verification.md). |
| Review and access | Pull requests require CI checks and branch protection. Collaborator access is reviewed under [GOVERNANCE.md](../GOVERNANCE.md). |
| Vulnerability disclosure | Private reporting and public advisory process are documented in [SECURITY.md](../SECURITY.md) and [security-advisories.md](security-advisories.md). VEX handling is in [vex.md](vex.md). |
| Documentation | User/API guides, support policy, threat model and contribution rules are in the repository and linked from the README. |

## Findings and actions

| ID | Severity | Finding | Action | Owner | Status |
|---|---|---|---|---|---|
| A-1 | Low | Release assets before 2026-12-29 had no project checksum manifest or signature. | Add Sigstore signing of `SHA256SUMS` to the release workflow and document verification. | Maintainer | Implemented in the compliance pull request; verify first signed release after merge. |
| A-2 | Low | The repository has one maintainer, so independent review cannot be guaranteed for every change. | Keep branch protection and code owner review settings current; record the limitation in the threat model. | Maintainer | Accepted residual risk; revisit if a second maintainer joins. |
| A-3 | Low | Dependency updates can lag between Dependabot runs. | Weekly Dependabot schedule plus OSV-Scanner on pull requests and weekly schedule. | Maintainer | Ongoing. |

## Review schedule

This self-assessment is reviewed at least every 12 months, after a security
incident, or before a major release. The next scheduled review is 2027-12-29.
