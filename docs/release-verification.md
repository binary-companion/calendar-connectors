# Verifying a release

`calendar-connectors` publishes source-only releases from
`https://github.com/binary-companion/calendar-connectors`. New releases include
a source archive, a checksum manifest and a Sigstore bundle that proves the
manifest came from this repository's release workflow.

## Release files

For a version such as `3.0.6`, the GitHub release contains:

| File | Purpose |
|---|---|
| `calendar-connectors-3.0.6.tar.gz` | Source archive of the tagged commit |
| `SHA256SUMS` | SHA-256 hash of each project-produced release asset |
| `SHA256SUMS.sigstore.json` | Sigstore bundle signing `SHA256SUMS` |

GitHub also adds its own automatically generated source links to the release.
Those links are not covered by the project manifest. Releases made before
2026-12-29 do not have the project manifest or bundle.

## Verify the checksum and signature

Install the GitHub CLI (`gh`), `cosign` and either `sha256sum` (Linux) or
`shasum` (macOS). Then, for example for `3.0.6`:

```sh
gh release download 3.0.6 \
  --repo binary-companion/calendar-connectors \
  --pattern 'calendar-connectors-3.0.6.tar.gz' \
  --pattern 'SHA256SUMS' \
  --pattern 'SHA256SUMS.sigstore.json'

sha256sum -c SHA256SUMS
# macOS: shasum -a 256 -c SHA256SUMS
```

The expected output is:

```text
calendar-connectors-3.0.6.tar.gz: OK
```

Now verify that the manifest was signed by the repository's release workflow:

```sh
cosign verify-blob SHA256SUMS \
  --bundle SHA256SUMS.sigstore.json \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github\.com/binary-companion/calendar-connectors/\.github/workflows/release\.yml@refs/heads/main$'
```

A successful check prints `Verified OK` (older cosign versions print a
`Verification for SHA256SUMS` block with `The following checks were performed`).
The expected signer identity is:

- **Issuer:** `https://token.actions.githubusercontent.com`
- **Identity:** the workflow file
  `.github/workflows/release.yml` in `binary-companion/calendar-connectors`,
  running on `refs/heads/main`.

If either command fails, do not use the archive. Report the problem through
[SECURITY.md](../SECURITY.md).

## Expected release authoring process

The tag, release and signed manifest are created by the `Release` workflow in
this repository. Only commits on `main` are released. The workflow uses the
repository's GitHub OIDC token to sign the manifest with Sigstore; the signature
does not use a personal key. See `.github/workflows/release.yml` and
[CHANGELOG.md](../CHANGELOG.md).
