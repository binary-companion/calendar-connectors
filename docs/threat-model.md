# Threat model

This threat model covers the `calendar-connectors` library, its release process
and its GitHub repository. It was reviewed on 2026-12-29 and is updated when the
public API, trust boundaries or release process changes.

## Scope and trust boundaries

`calendar-connectors` is a portable Rust library. It does not include an HTTP
client, keychain, sign-in UI, filesystem policy or clock. A host application
supplies those through traits.

```text
Calendar provider (Google, Microsoft, CalDAV, iCalendar link)
        |
        | HTTPS responses and untrusted calendar data
        v
Host application (credentials, HTTP transport, UI, storage)
        |
        | trait calls and owned values
        v
calendar-connectors crates
        |
        v
Host-provided HttpTransport, CredentialStore, SyncStateStore, clock and diagnostics
```

Trust boundaries:

1. **Provider/server to library:** all HTTP bodies, headers, redirects, URLs,
   XML and iCalendar content are untrusted input.
2. **Host to library:** the host is trusted to supply credentials and storage,
   but its transport and stores are interfaces the library must not bypass.
3. **Library to host:** returned events, errors and diagnostics may contain
   untrusted text and must not contain credentials.
4. **Contributor to release:** pull requests, branches and Actions metadata are
   untrusted; signing and publishing are limited to reviewed commits on `main`.

## Assets

- OAuth access and refresh tokens, PKCE verifiers and authorization codes.
- Calendar data: event titles, descriptions, attendees, locations, notes,
  conference links and attachments.
- Host files holding connection configuration and sync state.
- Release integrity: tags, source archives, checksum manifests and signatures.
- CI credentials and repository permissions.

## Actors

- Calendar provider or attacker controlling provider responses or links.
- Malicious or compromised remote host or redirect target.
- Malicious contributor opening a pull request or issue.
- A host application that logs or forwards library output.
- A person with a stolen repository or release credential.

## Threats and mitigations

| Threat | Mitigation |
|---|---|
| Malformed provider response exhausts memory or panics the process | Parsers return errors for invalid input; `unwrap_used`, `expect_used` and `panic` are denied; parsers have conformance and negative tests. |
| Server redirects a bearer token to another host | Host contract forbids forwarding `Authorization` to another host; the library rejects unexpected redirects and non-Graph next/delta links. |
| Token or authorization code leaks into logs, errors or `Debug` output | Credentials are only placed in request headers or token-endpoint bodies; errors and diagnostics redact or omit secrets; host contract requires keeping `Network` messages clean. |
| Malicious iCalendar or WebDAV XML injects unexpected data | Structured parsers validate fields and return errors; no untrusted HTML or scripts are rendered by the library. |
| Host sync-state or connection files are tampered with locally | Files are host-owned; parsed values are validated and no code execution is performed. Local file permissions are the host's responsibility. |
| Supply-chain crate or action compromise | Exact Cargo pins, committed `Cargo.lock`, `--locked`, permissive licence allowlist, pinned Actions SHAs, `cargo deny check`, OSV-Scanner and Semgrep gates. |
| Malicious pull request accesses release secrets | CI runs with read-only tokens; secrets are only in protected environments used by workflows on `main`; pull requests never use privileged credentials. |
| Release archive is replaced or tampered with | Releases are built from `main`, tags are protected, and new releases publish a SHA-256 manifest signed with Sigstore keyless OIDC. |
| Dependency vulnerability is exploited | Advisory scanning and remediation thresholds in [vulnerability-management.md](vulnerability-management.md); non-exploitable findings require VEX review. |

## Out of scope and residual risks

- The host application's handling of credentials, UI spoofing and local file
  permissions are outside this library and must be assessed by the host.
- The library relies on the host's TLS implementation and on providers keeping
  their endpoints secure.
- A zero-day in Rust, a dependency or a provider API cannot be prevented by this
  repository alone; detection and response follow the vulnerability policy.
- The repository currently has a single maintainer, so review and incident
  response depend on that person and their account security. Two-factor
  authentication and least-privilege access are required.

## Review

The maintainer reviews this model at least every 12 months, after a confirmed
security incident, and before a major release or a new data flow.
