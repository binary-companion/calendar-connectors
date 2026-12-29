# Secrets and credentials policy

`calendar-connectors` keeps credentials out of source code, build logs and
release artifacts. This policy covers maintainers, contributors and CI.

## Storage and access

- Repository and organization credentials are stored in GitHub encrypted
  Actions secrets, environment secrets or organization secrets. Secrets are
  scoped to the job and environment that need them.
- The release notification job uses the repository variable `BUMP_APP_ID`
  and the secret `BUMP_APP_PRIVATE_KEY` inside the protected `bump` environment.
  The issue-tracking workflow uses the repository variable `APP_ID` and the
  secret `APP_PRIVATE_KEY` inside the protected `tracking` environment. The other
  workflows use only the short-lived `GITHUB_TOKEN` with explicit least-privilege
  permissions.
- Release source signing uses Sigstore keyless signing through GitHub's OIDC
  identity. No long-lived signing key is stored in the repository.
- Local credentials are kept in the developer's credential manager or ignored
  environment files. They are never committed. OAuth tokens, refresh tokens and
  calendar data used in tests must be fake or synthetic.
- Collaborators do not receive secret access by default. Secret and environment
  access follows the review policy in [GOVERNANCE.md](../GOVERNANCE.md).

## Rotation and removal

- Each GitHub App private key (`BUMP_APP_PRIVATE_KEY` and `APP_PRIVATE_KEY`) is
  rotated at least every 12 months, when a maintainer leaves, or immediately
  after suspected exposure.
- A leaked or suspected credential is revoked first, then replaced. Because
  secrets are scoped to the `bump` environment, the replacement is stored there
  and the old key is disabled in the GitHub App settings.
- Short-lived `GITHUB_TOKEN` and OIDC credentials need no manual rotation; they
  expire at the end of the job.
- If a credential is exposed, follow the incident steps below.

## Incident response

1. Stop the affected workflow or revoke the credential.
2. Remove the secret from git history if it was committed, and rotate it.
3. Review audit logs and workflow runs for misuse.
4. Record the incident privately and publish a security advisory if users were
   affected.

## Contributor rules

Do not include tokens, passwords, private keys, calendar exports or personal
data in commits, issues or logs. Pre-commit and push protection plus GitHub
secret scanning are enabled on the public repository. Report a leaked secret
privately through [SECURITY.md](../SECURITY.md).
