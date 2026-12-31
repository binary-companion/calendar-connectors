# calendar-connectors agent guide

## What this is

The portable calendar connector library used by TimeTug (Mac now, Windows next). It is a Rust Cargo workspace of eight crates. Stable Rust releases come from `main`; the historical 1.x Swift package remains available at its release tags. This branch prepares 3.0; it does not publish it.

The library imports nothing from TimeTug and nothing platform specific. Platform adapters (Keychain, Network.framework loopback, EventKit, Windows Credential Locker, the HTTP stack) live in the hosts and are reached through traits, never here (`docs/host-http-contract.md`). It builds and passes its tests on macOS, Linux, Windows x64 and Windows ARM64.

## The Rust workspace

- Layout: a Cargo workspace at the root, one crate per former Swift product in `crates/` (`calendar-core`, `calendar-oauth`, `calendar-ical`, `calendar-google`, `calendar-microsoft`, `calendar-caldav`, `calendar-ical-subscription`, `calendar-test-support`). The dependency table is `ALLOWED` in `scripts/ci/check-crate-architecture.py`. `Cargo.lock` is committed. A new crate needs a line in that table, tests and an entry in `docs/api.md`.
- Public surface: `docs/api.md` (the Rust API reference; its examples are files under `crates/*/examples/` that `cargo test` runs, so change the example and regenerate the listing together); what a host owes for HTTP: `docs/host-http-contract.md`. `docs/behaviour-contract-1x.md` is the Swift-era behaviour text.
- Toolchain: pinned in `rust-toolchain.toml` (1.99.1, with rustfmt, clippy and the targets of design section 6.4); raise it only in a reviewed pull request, together with `timetug-shared`. External crates are pinned exactly in `[workspace.dependencies]`; a crate not on the list of conventions section 3 needs a decision record, and `deny.toml` (the `allow` list), `EXTERNAL` in the architecture script and the pin must change together. `tokio` has only `rt`, `time`, `sync`, `macros` (`scripts/ci/check-tokio-features.py`). `cargo-deny` is pinned at 0.20.2 in the `rust-lint` job of `ci.yml`.
- Rules for the code: the conventions file `docs/superpowers/plans/2026-11-10-rust-port-conventions.md` in `timetug` (design section 6.3 holds the language rules). Open pull requests against `main`; never push directly to `main` or `v2`.
- Microsoft sign-in requests read-only scopes (`scripts/ci/check-repository-contracts.py` pins the list in `crates/calendar-microsoft`); widening them is a deliberate, reviewed change.
- Connector code takes time from the caller (`Now` or an explicit `Timestamp`), not from Jiff's `Timestamp::now` or `ZonedDateTime::now`. Host examples and opt-in live test helpers supply the clock. The engine's `check-no-clock.py` and the third-party notices for its distributed binaries live in `timetug-shared`, not this source-only repository (see `docs/licensing.md`).
- The program's design, conventions and tracker are in the `timetug` repository under `docs/superpowers/`; this repository's records are in `docs/history/rust-port/` (see the history README for the last dual-language commit).

### Frozen data

- `fixtures/persisted-formats/<version>/`: files that release's own code wrote, the way hosts keep them on users' disks (see Backward compatibility). Never edited; moved here from `Tests/PersistedFormats/` with the Swift package's removal, byte for byte.
- `vectors/`: reference answers the Swift 1.2.0 code produced, replayed by the Rust tests (`vectors/README.md`). Never regenerate or change the exported cases. Record intentional Rust behaviour changes in new, hand-written vector cases.
- `docs/history/rust-port/swift-tests-baseline.txt` and `test-parity.md`: the Swift tests that existed at the baseline and the Rust test that replaced each. These are historical records; `rust-lint` checks the Rust test count floor per crate instead.

## Repositories

- `calendar-connectors` (this repository): the library. Stable releases are `X.Y.Z` tags from `main`; the manual `2.0.0-<name>` prerelease path from `v2` is historical, not the path for 3.0.
- `timetug-shared`: the Rust engine, the C interface and the .NET package. Depends on this library by git tag.
- `timetug`: the Mac app and the product website.
- `timetug-windows` (later): the WinUI app.

Dependency direction: `calendar-connectors` <- `timetug-shared` <- the apps; the Mac app consumes the connector through Shared rather than pinning it directly.

## Backward compatibility

Owner rule (2026-10-16): within a major version, a release of this library must drop into an existing front end with no change to that front end; front ends are not released when the library is, and their releases stay owner-initiated. Additions are allowed. Removing, renaming or retyping anything, changing a value or a meaning, or modifying a persisted-format fixture needs the pull request label `semver:major` (which also makes the release a major version).

On every pull request the `compat` job of `ci.yml` compares with the baseline, the highest `X.Y.Z` tag reachable from the base branch (`scripts/ci/compat/compat.py`, an adapted copy of the one in `timetug-shared`; the repositories do not depend on each other, so change both on purpose; its tests are `scripts/ci/tests/test_compat.py`). Against the 3.0 release base on `main` that tag is `2.0.12`. CI checks persisted formats:

1. Persisted data: `fixtures/persisted-formats/<version>/` holds files that release's own code wrote: `connections.json` (a connection of every kind with the `config` keys its kind writes) and `sync-state.json` (the Google and Microsoft calendar-set keys and tokens, Microsoft's stored delta positions, and the CalDAV list signature and markers). They are strictly add-only: an existing file never changes, even by whitespace, and is never deleted; a new version directory is fine. Older Swift tags kept them under `Tests/PersistedFormats/`; the job handles both layouts with `compat.py frozen "$BASELINE" --strict fixtures/persisted-formats --moved Tests/PersistedFormats=fixtures/persisted-formats`: a baseline file must exist byte-identical at its old path or at the same place under the new one. The `persisted_format_tests.rs` files of the crates load them with the current code and check the meaning (each connection still opens through its kind, tokens and delta positions still parse, the same CalDAV calendars still give the stored signature). When a release changes what it writes, add `fixtures/persisted-formats/<that version>/` generated with that release's code and load it in the tests too.

The Swift public API diff (`swift package diagnose-api-breaking-changes`) is historical. There is no automated Rust API diff yet; reviewers must enforce the compatibility rule against the published Rust API. The planned 3.0 exceptions are documented in `docs/api.md`.

Not covered: changed behaviour behind an unchanged API, and the provider responses the library parses (they live inline in the tests, which run against the current code only).

With the `semver:major` label the `compat` comparison is skipped with a notice; the fixtures remain frozen and the workspace tests still replay them. The comparison also does not run on pushes or before the first stable release. Adding or removing a label re-runs CI.

## Verify

`cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check && cargo deny check && python3 scripts/ci/check-crate-architecture.py && python3 scripts/ci/check-tokio-features.py && python3 scripts/ci/check-test-count.py && python3 scripts/ci/check-repository-contracts.py`, the shell tests `scripts/release/tests/test-next-version.sh`, `scripts/release/tests/test-release-version-step.sh` and `scripts/release/tests/test-tag-release-commit.sh`, the release-script unit tests `python3 -m unittest discover -s scripts/release/tests -p 'test_*.py'`, and the Python unit tests `python3 -m unittest discover -s scripts/ci/tests -p 'test_*.py'` (they include `test_compat.py` and `test_classify_push.py`). The contracts check and the Python unit tests need PyYAML: install `scripts/ci/requirements-test.txt` into a venv (CI uses `build/venv`) and run them with its interpreter in place of `python3`; `test-release-version-step.sh` takes that interpreter as `PYTHON`. Put the pinned toolchain first on `PATH` if `rustup` is not managing it.

In CI the jobs are:

- `macos`, `linux`, `windows-x64`, `windows-arm64`: `cargo test --workspace --locked` and a release build on that platform.
- `architecture`: crate architecture, tokio features, repository contracts, the release-script tests and the Python unit tests.
- `rust-lint`: rustfmt, clippy `-D warnings`, `cargo deny check`, the per-crate Rust test count floor.
- `rust-targets`: release builds for the other Apple targets (macOS x86_64, iOS device and simulator).
- `compat`: pull requests only (see Backward compatibility).

The job ids are the status-check names the rulesets match: renaming a job makes its required check unreported and the pull request unmergeable, and `check-repository-contracts.py` fails when one goes missing. The weekly `vectors-drift.yml` replays the vectors on the current macOS and Linux runner images (see its header for when it actually runs).

## Release flow

Do not tag by hand. A push to `main` runs `release.yml`. A read-only preflight compares the push's exact `before` and `after` trees with `scripts/ci/classify-push.py`. A non-empty diff limited to ordinary non-executable `README.md` and eligible `docs/**/*.md` files skips release, the tag and the downstream notification (not CI). Hidden paths, legal/notice files, workflows and build/test inputs are excluded: here that is `docs/api.md` (its examples are `include_str!` by the crate example tests); the Rust port records under `docs/history/rust-port/` are history and count as documentation; non-Markdown files under `docs/`, mode changes and symlinks are never docs-only. Code, mixed changes, empty diffs and unusable endpoints take the normal release path. A failed preflight job blocks automatic publication; manual dispatches (recovery and `v2` prereleases) do not use the preflight.

The `release` concurrency group uses `queue: max` with `cancel-in-progress: false`: GitHub keeps up to 100 pending runs of the group, instead of the default single queue where a newly queued push replaces the pending run. Under normal queue capacity a docs push no longer replaces a pending code release, so its `semver:*` labels are not lost; only a full queue (100 pending runs) cancels a new run, and it cancels the newcomer. `queue` cannot be combined with `cancel-in-progress: true` (a workflow validation error). actionlint 1.7.12, the latest as of 2026-12-10, does not know the key yet and reports `unexpected key "queue" for "concurrency" section (syntax-check)`; it is an upstream gap, not a repository error, and the setting is GitHub-documented.

Before it tags anything, `publish` runs `scripts/release/wait-for-platform-ci.py` (tests: `scripts/ci/tests/test_wait_for_platform_ci.py`), which waits up to three hours for `macos`, `linux`, `windows-x64`, `windows-arm64` and `rust-targets` of the CI run of that push to succeed; this also covers manual dispatches from `main`, but not the `v2` prerelease. A job that ran and failed, or was skipped, stops the release at once. A job that never got a runner is waited for while `retry-runners.yml` can still rerun the run, and stops the release when it cannot. To recover a stopped release, rerun the failed CI jobs, then the failed Release jobs. CI runs of pushes to `main` therefore do not cancel each other.

A failed `Release` run rerun after a later commit was released does nothing: the version step skips it, so it cannot reuse or undercut the newer version. A rerun uses the workflow of its own commit, so this does not protect runs of commits from before the check existed: do not rerun those once a later version is out.\n\nOn the normal release path, the highest `semver:*` label among the pull requests merged since the latest tag picks the bump (patch by default), including commits from pushes that didn't publish. The workflow tags and publishes. After a version is published, the `notify` job of `release.yml` dispatches `library-released` only to `timetug-shared`; a failed dispatch fails the job. Shared's dependency-bump workflow can open a PR for supported bumps but does not automatically adopt a new major. Neither app receives a Connector dispatch or publishes as a side effect.

### Releases and release commits

A stable release is tagged on a **release commit**: parent, the released `main` commit; subject, `Release X.Y.Z`; only changes, `Cargo.toml` and `Cargo.lock` with the version in place of `0.0.0` (`scripts/release/tag-release-commit.sh`). The tag is on no branch, so "the latest release" is defined by `scripts/release/release-tags.py`, which `release.yml` and `compat.py` call. Never use `git tag --merged` or `git describe` to find it. If a run tags but fails to create the GitHub release, dispatch `Release` with that version; re-running the push run skips a tagged commit.

The legacy Rust prerelease path is a manual `Release` dispatch on `v2` with the `prerelease` input. It creates a GitHub prerelease such as `2.0.0-alpha.1`, without a package or a downstream dispatch. Merging to `v2` releases nothing. This path is not used for 3.0. The `prerelease` job runs on the `v2` ref only and fails on any other; `scripts/release/next-version.sh --prerelease <name>` builds and validates the version, and the job's version step refuses a tag name that already points at another commit. Prerelease tags never count as the compatibility baseline or as the latest release (only strict `X.Y.Z` tags do).

Breaking changes to the public API need `semver:major`. The planned Connector 3.0 PR targets `main` and must carry that label. Include the exact **Timestamp reads** note from `docs/api.md` in the 3.0 PR description under **Breaking changes** and in the authorized GitHub release body. The agent never merges or publishes; the owner must explicitly approve each release-producing PR with its publication effect stated.

## Finding code

- If your agent has a semantic code-index skill (in Claude Code and Codex, the `index` skill), use it in this repo without asking first; this is standing permission. At the start of a task check its status. If this checkout is not indexed, or files changed a lot since the last index, run the (incremental) index. A new checkout or worktree is seeded from the index that the `Code index` workflow publishes from `main` (artifact `qindex`, fetched with `gh`), so the first run only embeds what differs from `main` and takes seconds. Without a compatible published index a full build takes many minutes: start it in the background and keep working with grep until it finishes. Then search the index before broad grepping or reading many files, and read the hit ranges rather than trusting snippets. Use grep for exact identifiers and strings. `.qindexignore` lists paths the index leaves out.
- Without such a skill, start from `crates/` (one directory per crate) and grep.
- Exact references ("who uses or calls this?", definitions, implementations) come from Serena (symbol tools over rust-analyzer) when your agent has it; use it before grep. Run `cargo check --workspace --all-targets` first so the language server has an index.

## CI workflows

- `.github/workflows/index.yml` (`Code index`): on pushes to `main` builds the semantic code index incrementally from the previous `qindex` artifact against a throwaway Qdrant and publishes it as the `qindex` artifact (90 days) for agents' index skill. `scripts/dev/qindex.py` is a copy of the index skill's script (`~/.agents/skills/index/scripts/qindex.py`): keep the two identical (`diff` them) and keep the library versions in the workflow equal to the skill's. The export records the model and chunker version, and the skill refuses an index that does not match and builds locally instead.
- `.github/workflows/release.yml` (`Release`): see "Release flow". Its tests are `scripts/release/tests/`, `scripts/ci/tests/test_classify_push.py` and the preflight/publish/concurrency shape checks in `scripts/release/tests/test-release-version-step.sh`.
- `.github/workflows/retry-runners.yml` (`Retry unassigned runners`): on a completed `CI` or `Release` run, reruns the failed jobs up to three times, 10 minutes apart, only when every failed or cancelled job never got a runner and has the annotation `not acquired by Runner`. A run with any other failure is left alone. It checks out no code. Its tests are `scripts/ci/tests/test_retry_runners.py` and `scripts/ci/tests/test_wait_for_platform_ci.py`.

## Tracking work

Work here is tracked in GitHub issues and the **Libraries** org project, not in progress documents. Follow the [`tracking-work-in-issues`](https://github.com/binary-companion/timetug/blob/master/.agents/skills/tracking-work-in-issues/SKILL.md) skill (in `binary-companion/timetug`): where an issue goes, what it contains, status and the Agent field, sub-issues and blockers, and owner steps as Manual Tasks in the private `binary-companion/manual-configuration` repository. Each issue must be readable on its own, and a pull request closes its issue with `Fixes #N`.
