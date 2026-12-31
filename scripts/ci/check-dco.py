#!/usr/bin/env python3
"""Require a Developer Certificate of Origin sign-off on every non-merge commit.

A sign-off must normally match the commit author email. Dependabot commits may
use GitHub's fixed Dependabot sign-off only when GitHub verifies the same commit
as a valid GitHub-signed commit attributed to the official Dependabot account.

Usage: check-dco.py BASE_SHA HEAD_SHA
"""
import json
import os
import re
import subprocess
import sys

DEPENDABOT_NAME = "dependabot[bot]"
DEPENDABOT_EMAIL = "support@github.com"
DEPENDABOT_USER_ID = 49699333
WEB_FLOW_LOGIN = "web-flow"

TRAILER = re.compile(r"^Signed-off-by:\s*(.+?)\s*<([^>]+)>\s*$", re.I | re.M)

VERIFY_QUERY = """
query($owner: String!, $name: String!, $oid: GitObjectID!) {
  repository(owner: $owner, name: $name) {
    object(oid: $oid) {
      ... on Commit {
        oid
        author {
          user {
            login
            databaseId
          }
        }
        signature {
          isValid
          state
          wasSignedByGitHub
          signer {
            login
          }
        }
      }
    }
  }
}
"""


def git(*args):
    return subprocess.check_output(["git", *args], text=True)


def signoffs(message):
    return [(name.strip(), email.strip()) for name, email in TRAILER.findall(message)]


def verify_dependabot_commit(commit):
    repository = os.environ.get("GITHUB_REPOSITORY", "")
    if repository.count("/") != 1 or not all(repository.split("/")):
        return False, "GITHUB_REPOSITORY is not set to owner/name"
    owner, name = repository.split("/", 1)
    try:
        completed = subprocess.run(
            [
                "gh", "api", "graphql",
                "-f", f"query={VERIFY_QUERY}",
                "-f", f"owner={owner}",
                "-f", f"name={name}",
                "-f", f"oid={commit}",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        return False, f"could not run gh: {error}"
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip().splitlines()
        return False, "GitHub API request failed" + (f": {detail[0]}" if detail else "")
    try:
        payload = json.loads(completed.stdout)
    except json.JSONDecodeError:
        return False, "GitHub API returned invalid JSON"
    if payload.get("errors"):
        first = payload["errors"][0]
        return False, f"GitHub API error: {first.get('message', 'unknown error')}"
    repository_data = (payload.get("data") or {}).get("repository") or {}
    node = repository_data.get("object") or {}
    author = node.get("author") or {}
    user = author.get("user") or {}
    signature = node.get("signature") or {}
    signer = signature.get("signer") or {}
    checks = [
        (node.get("oid") == commit, "returned commit does not match"),
        (user.get("login") == DEPENDABOT_NAME, "author is not dependabot[bot]"),
        (user.get("databaseId") == DEPENDABOT_USER_ID, "author is not the official Dependabot account"),
        (signature.get("isValid") is True, "signature is not valid"),
        (signature.get("state") == "VALID", "signature state is not VALID"),
        (signature.get("wasSignedByGitHub") is True, "commit was not signed by GitHub"),
        (signer.get("login") == WEB_FLOW_LOGIN, "signer is not GitHub web-flow"),
    ]
    for condition, reason in checks:
        if not condition:
            return False, reason
    return True, ""


def check_commit(commit):
    email = git("log", "-1", "--format=%ae", commit).strip()
    message = git("log", "-1", "--format=%B", commit)
    trailers = signoffs(message)
    if any(address.lower() == email.lower() for _, address in trailers):
        return True
    dependabot_signoff = any(
        name == DEPENDABOT_NAME and address.lower() == DEPENDABOT_EMAIL
        for name, address in trailers
    )
    if dependabot_signoff:
        verified, reason = verify_dependabot_commit(commit)
        if verified:
            return True
        print(
            f"::error::Commit {commit} has the Dependabot sign-off, but GitHub does not verify it as a "
            f"valid GitHub-signed commit by {DEPENDABOT_NAME}: {reason}."
        )
        return False
    print(f"::error::Commit {commit} lacks a Signed-off-by trailer matching its author <{email}>.")
    return False


def main(argv):
    if len(argv) != 3:
        print("usage: check-dco.py BASE_SHA HEAD_SHA", file=sys.stderr)
        return 2
    base, head = argv[1:3]
    commits = git("rev-list", "--no-merges", f"{base}..{head}").splitlines()
    failed = False
    for commit in commits:
        if not check_commit(commit):
            failed = True
    if failed:
        print("All commits must be signed off with `git commit -s`.")
        return 1
    print(f"DCO satisfied for {len(commits)} commit(s).")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
