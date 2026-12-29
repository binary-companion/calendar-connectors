# VEX statements

`calendar-connectors` uses OpenVEX to record dependency vulnerabilities that
scanners report but that do not affect released software. The machine-readable
document is [`vex.json`](../vex.json).

## Current statements

There are no active non-exploitable statements as of 2026-12-29. No vulnerability
has been suppressed in `deny.toml` or the Semgrep gate.

## When a statement is added

A VEX statement is added only after the maintainer reviews the vulnerable
component and confirms that the affected code cannot execute in this library or
that a compensating control prevents exploitation. Each statement records:

- the product and subcomponent;
- the vulnerability identifier and affected version range;
- a status such as `not_affected` or `fixed`;
- a justification and impact statement;
- the review date and an expiry review date (at most 90 days).

Statements are reviewed at each release and at least every 90 days. If a
statement is no longer valid, the matching finding blocks merge and release again
under [vulnerability-management.md](vulnerability-management.md). VEX records are
public and changes are made by pull request.
