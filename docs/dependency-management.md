# Dependency management

This document describes how `calendar-connectors` selects, obtains, tracks and
updates its dependencies. It covers the Rust workspace and the GitHub Actions
used by the repository.

## Selection

The library is a portable Rust workspace with eight crates. Dependencies are
chosen only when the standard library or an existing crate cannot meet the need
without duplicating code. Selection considers:

- a permissive licence accepted by `deny.toml` (MIT, Apache-2.0, BSD-2-Clause,
  BSD-3-Clause, ISC, Unicode-3.0, Unicode-DFS-2016 or Zlib);
- active maintenance, a clear security contact and a reasonable dependency tree;
- portability across macOS, Linux, Windows x64, Windows ARM64, iOS and Android;
- no wildcard versions and no feature that enables a network client or filesystem
  policy inside this library.

The dependency rules are enforced by `scripts/ci/check-crate-architecture.py`.
The allowed external crates and licence rules live in `deny.toml`. Adding a new
crate requires a reviewed pull request; adding a copyleft licence is an owner
decision.

## Obtaining and locking

External crates are obtained from crates.io and pinned to exact versions in the
workspace `Cargo.toml` (for example `serde = "=1.0.230"`). `Cargo.lock` is
committed and CI builds and tests with `--locked`, so a build uses the recorded
versions and checksums. The repository does not publish crates to crates.io and
consumers pin the library by release tag.

GitHub Actions are pinned to full commit SHAs with a version comment in every
workflow. Dependabot proposes weekly updates for Cargo dependencies and GitHub
Actions; a reviewer checks the changelog and CI before merging.

## Tracking and checks

- `cargo deny check` runs in the `rust-lint` CI job. It checks advisories,
  licences, bans and duplicate versions against `deny.toml` and the committed
  lockfile.
- `.github/workflows/security.yml` runs OSV-Scanner recursively on every pull
  request, push to `main`, and weekly schedule. A known vulnerability fails the
  `sca` job.
- The release workflow uses the same locked dependencies and does not fetch
  unrecorded crates. Source-only releases have no compiled SBOM; compiled
  downstream products generate their own SBOM from their lockfiles.
- Dependency findings and remediation thresholds are in
  [vulnerability-management.md](vulnerability-management.md). The licence
  position for downstream products is in [licensing.md](licensing.md).

## Update process

1. Dependabot or a maintainer opens a focused pull request with the lockfile or
   workflow change.
2. CI runs the full workspace test matrix, `cargo deny check`, repository
   contracts, OSV-Scanner and Semgrep.
3. The maintainer reviews the diff, release notes and licence impact, then
   merges. Security fixes follow the time limits in
   [vulnerability-management.md](vulnerability-management.md).
