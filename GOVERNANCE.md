# Governance

This document describes who is responsible for `calendar-connectors` and how
access to sensitive project resources is granted and reviewed.

## Roles and responsibilities

| Role | Who | Responsibilities |
|---|---|---|
| Owner and maintainer | Scott O'Bryan ([@darkarena1](https://github.com/darkarena1)), Binary Companion LLC | Final decisions on releases, public API and compatibility, security response, repository settings, branch rulesets, workflows, secrets and collaborator access. |
| Contributors | Anyone who opens an issue or pull request | Propose focused changes, follow [CONTRIBUTING.md](CONTRIBUTING.md), add tests for behaviour changes and sign off every commit under the DCO. |
| Security reporters | Members of the public | Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). |
| Users and downstream maintainers | Projects that consume a release tag | Report defects through GitHub Issues and keep their chosen release tag current. |

The project currently has one maintainer. Contributions are reviewed by the
maintainer before merge. The maintainer is also the release manager and the
security contact.

## Collaborator and permission review policy

Access to sensitive resources is limited to the people who need it. Before a
collaborator is granted escalated permissions, the current owner or maintainer
must review and approve the grant.

Escalated permissions include repository write, maintain or admin roles,
organization roles that can change repository settings, bypass permissions on a
ruleset, access to Actions secrets or environment approvals, and permission to
publish release packages or tags.

The review must:

1. confirm the person's identity and affiliation, such as a known GitHub account
   or trusted organization;
2. record the requested role and the reason it is needed in a private maintainer
   record;
3. grant only the minimum role and access required for the task;
4. avoid sharing accounts or credentials between people.

The owner reviews collaborator access at least every 12 months and when a
person's responsibilities change. Access is removed promptly when it is no
longer needed or when a collaborator leaves the project. Security reports and
incident handling follow [SECURITY.md](SECURITY.md) and
[docs/vulnerability-management.md](docs/vulnerability-management.md).

Changes to this policy are made by pull request and are visible in the public
repository history.

## Non-author approval

This project has a single maintainer, so non-author approval cannot currently be met: the maintainer bypasses
the one-approval ruleset rule to merge their own work. When a second maintainer joins, that bypass will be
removed and non-author approval will be enforced for every change to the primary branch.
