# Contributing to calendar-connectors

Thanks for helping improve the portable calendar connector library. Read
[`AGENTS.md`](AGENTS.md) first: it describes the workspace layout, dependency rules,
compatibility rules and frozen data.

## Build and test

The toolchain is pinned in `rust-toolchain.toml`.

```sh
cargo test --workspace --locked
```

Run the contract and architecture checks from `scripts/ci/` when your change touches
dependencies, public API or persisted formats. `AGENTS.md` lists the rules for new crates,
dependency pins and `docs/api.md`.

## Pull requests

- Open pull requests against `main`; do not push directly to `main` or `v2`.
- Keep each pull request focused, and explain the reason for the change.
- Add or update tests for behaviour changes. Do not edit files under
  `fixtures/persisted-formats/` or regenerated vectors.
- Update `docs/api.md` and its examples when the public API changes.
- Use the `semver:major` label only when the change requires a major release.
- All required CI checks must pass before merge, including the `DCO` check,
  `sca`, `sast` and the existing CI jobs.
- Sign off every commit under the Developer Certificate of Origin with
  `git commit -s`. The `Signed-off-by` line must match the commit author name and
  email. Do not add a sign-off for another person. The `.github/workflows/dco.yml`
  check verifies every non-merge commit in a pull request. For Dependabot pull
  requests it also accepts Dependabot's fixed
  `Signed-off-by: dependabot[bot] <support@github.com>` line, but only when GitHub
  verifies the commit as GitHub-signed and attributed to the official Dependabot
  account.

Read [GOVERNANCE.md](GOVERNANCE.md) for roles and access policy,
[SUPPORT.md](SUPPORT.md) for support, and
[docs/vulnerability-management.md](docs/vulnerability-management.md) for the
security checks.

Licensed under the MIT license. See [`LICENSE`](LICENSE).
