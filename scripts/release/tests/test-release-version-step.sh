#!/usr/bin/env bash
# Tests the "Compute the version" step of .github/workflows/release.yml and pins the shape of the
# workflow's notify job (the dispatch to the dependent, timetug-shared).
#
# The step's run: script is extracted from the workflow and executed in throwaway git repositories
# with a stub `gh` on PATH, so the real script is what is tested, not a copy of it.
# PYTHON selects the interpreter that has PyYAML (CI points it at build/venv/bin/python).
# WORKFLOW selects the workflow file (default .github/workflows/release.yml).
# STEP_SHELL selects the shell that runs the step (default bash).
set -euo pipefail
cd "$(dirname "$0")/../../.."
ROOT="$PWD"
PYTHON="${PYTHON:-python3}"
STEP_SHELL="${STEP_SHELL:-bash}"
WORKFLOW="${WORKFLOW:-.github/workflows/release.yml}" # overridable so a mutated copy can be checked
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# --- extract the step and check the shape of the job it belongs to ---
"$PYTHON" - "$WORKFLOW" "$T/step.sh" "$T/step-env" <<'PY'
import re, sys, yaml
workflow, script, envfile = sys.argv[1:]
job = yaml.safe_load(open(workflow))['jobs']['publish']
def check(condition, message):
    if not condition:
        sys.exit(f'FAIL: {workflow}: {message}')
check(job.get('if') == "github.ref == 'refs/heads/main' && inputs.prerelease == ''",
      "job publish must run only for refs/heads/main and never for a dispatch that carries a prerelease")
check(job.get('environment') == 'publish', "job publish must use the publish environment")
checkout = [s for s in job['steps'] if str(s.get('uses', '')).startswith('actions/checkout@')]
check(len(checkout) == 1, "job publish must have exactly one checkout step")
check(re.search(r'@[0-9a-f]{40}$', checkout[0]['uses'].split()[0]), "checkout must be pinned to a commit SHA")
check(checkout[0].get('with', {}).get('persist-credentials') is False, "checkout must set persist-credentials: false")
check(checkout[0]['with'].get('fetch-depth') == 0, "checkout must fetch the full history and the tags")
steps = [s for s in job['steps'] if s.get('id') == 'version']
check(len(steps) == 1, "job publish must have exactly one step with id: version")
open(script, 'w').write(steps[0]['run'])
open(envfile, 'w').write('\n'.join(sorted(steps[0].get('env', {}))) + '\n')
PY
[ "$(cat "$T/step-env")" = "$(printf 'GH_TOKEN\nOVERRIDE\nREPO\nSHA')" ] ||
  fail "the step's env changed ($(tr '\n' ' ' < "$T/step-env")); update this harness"

# --- the notify job: pinned shape, then its dispatch step executed against a stub gh ---
"$PYTHON" - "$WORKFLOW" "$T/notify.sh" <<'PY'
import re, sys, yaml
workflow, script = sys.argv[1:]
jobs = yaml.safe_load(open(workflow))['jobs']
def check(condition, message):
    if not condition:
        sys.exit(f'FAIL: {workflow}: notify: {message}')
check('notify' in jobs, "job notify must exist")
job = jobs['notify']
check(job.get('needs') in ('publish', ['publish']), "job notify must need exactly publish")
check(job.get('if') == "needs.publish.outputs.version != ''", "job notify must run only when publish released a version")
check(job.get('environment') == 'bump', "job notify must use the bump environment")
check(job.get('runs-on') == 'ubuntu-latest', "job notify must run on ubuntu-latest")
check('continue-on-error' not in job, "job notify must not set continue-on-error (a failed dispatch must fail the run)")
check(job.get('permissions') == {'contents': 'read'}, "job notify must have only contents: read")
steps = job['steps']
check(len(steps) == 2, "job notify must have exactly two steps (token, dispatch)")
token, dispatch = steps
for step in steps:
    check('continue-on-error' not in step, f"step {step.get('id') or step.get('name')!r} must not set continue-on-error")
check(token.get('id') == 'app', "the first step must be the token step with id: app")
check(token.get('uses') == 'actions/create-github-app-token@64ab729a6294000f5aa4a4bc0b73d1f32bc45510',
      "the token step must use actions/create-github-app-token pinned to the reviewed SHA")
check(token.get('with') == {'app-id': '${{ vars.BUMP_APP_ID }}',
                            'private-key': '${{ secrets.BUMP_APP_PRIVATE_KEY }}',
                            'owner': '${{ github.repository_owner }}',
                            'repositories': 'timetug-shared',
                            'permission-contents': 'write'},
      "the token step must be scoped to repositories: timetug-shared with only permission-contents: write (repository_dispatch) and read app-id/private-key from the bump environment")
check(dispatch.get('env') == {'GH_TOKEN': '${{ steps.app.outputs.token }}',
                              'VERSION': '${{ needs.publish.outputs.version }}'},
      "the dispatch step env must be exactly GH_TOKEN (app token) and VERSION (publish output)")
run = dispatch.get('run', '')
check('${{' not in run, "the dispatch script must not contain ${{ }} (the version only reaches it through env)")
check(re.search(r'for dependent in timetug-shared;\s*do', run) is not None,
      "the dispatch must loop over exactly: timetug-shared")
check(re.search(r'\btimetug\b(?!-shared)', run) is None,
      "the dispatch must not notify timetug any more: the Mac app no longer pins this library (phase 6 of the Rust program); only timetug-shared is told")
check('gh api "repos/binary-companion/$dependent/dispatches"' in run, "the dispatch must call repos/binary-companion/$dependent/dispatches")
fields = re.findall(r'-f\s+"?([^\s"]+)"?', run)
check(sorted(fields) == sorted(['event_type=library-released',
                                'client_payload[library]=calendar-connectors',
                                'client_payload[version]=$VERSION']),
      f"the dispatch fields must be exactly event_type, client_payload[library], client_payload[version] (got {fields})")
open(script, 'w').write(run)
PY
# --- the prerelease job (v2): pinned shape, then its version step executed in throwaway repositories ---
"$PYTHON" - "$WORKFLOW" "$T/prerelease.sh" <<'PY'
import re, sys, yaml
workflow, script = sys.argv[1:]
jobs = yaml.safe_load(open(workflow))['jobs']
def check(condition, message):
    if not condition:
        sys.exit(f'FAIL: {workflow}: prerelease: {message}')
check('prerelease' in jobs, "job prerelease must exist")
job = jobs['prerelease']
check(job.get('if') == "inputs.prerelease != ''", "job prerelease must run only when the prerelease input is set")
check('needs' not in job and 'environment' not in job, "job prerelease has no needs and no environment (the publish environment is limited to main)")
check(job.get('permissions') == {'contents': 'write'}, "job prerelease must have only contents: write")
check(not any('dispatches' in str(step.get('run', '')) or 'create-github-app-token' in str(step.get('uses', ''))
              for step in job['steps']), "job prerelease must not notify any dependent or mint an app token")
check('notify' in jobs and jobs['notify'].get('needs') in ('publish', ['publish']), "notify must depend on publish only, so a prerelease never notifies")
checkout = [s for s in job['steps'] if str(s.get('uses', '')).startswith('actions/checkout@')]
check(len(checkout) == 1 and re.search(r'@[0-9a-f]{40}$', checkout[0]['uses'].split()[0]), "one checkout pinned to a commit SHA")
check(checkout[0].get('with', {}).get('persist-credentials') is False and checkout[0]['with'].get('fetch-depth') == 0,
      "checkout must set persist-credentials: false and fetch-depth: 0")
steps = [s for s in job['steps'] if s.get('id') == 'version']
check(len(steps) == 1, "job prerelease must have exactly one step with id: version")
check(sorted(steps[0].get('env', {})) == ['PRERELEASE', 'REF', 'SHA'], "the version step env must be exactly PRERELEASE, REF, SHA")
check('${{' not in steps[0]['run'], "the version script must not contain ${{ }}")
creates = [s for s in job['steps'] if 'gh release create' in str(s.get('run', ''))]
check(len(creates) == 1 and '--prerelease' in creates[0]['run'] and '--target "$SHA"' in creates[0]['run'],
      "one step must run gh release create --prerelease --target \"$SHA\"")
open(script, 'w').write(steps[0]['run'])
PY

mkdir -p "$T/notify-bin"
# The stub records every call and fails (HTTP 502) for each dependent named in $NOTIFY_FAIL_FOR.
cat > "$T/notify-bin/gh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$NOTIFY_CALLS"
for failing in ${NOTIFY_FAIL_FOR:-}; do
  case " $* " in
    *" repos/binary-companion/$failing/dispatches "*) echo "gh: HTTP 502" >&2; exit 1 ;;
  esac
done
STUB
chmod +x "$T/notify-bin/gh"
NOTIFY_CALLS="$T/notify-calls"; export NOTIFY_CALLS
# run_notify <fail-for>: sets NOTIFY_STATUS and fills $NOTIFY_CALLS. The step runs under `bash -e`, as
# the runner runs a run: script with no shell: set.
run_notify() {
  : > "$NOTIFY_CALLS"; NOTIFY_STATUS=0
  NOTIFY_FAIL_FOR="${1-}" PATH="$T/notify-bin:$PATH" VERSION=1.2.3 GH_TOKEN=unused \
    "$STEP_SHELL" -e "$T/notify.sh" >/dev/null 2>&1 || NOTIFY_STATUS=$?
}
dispatch_call() { # dispatch_call <dependent>
  printf 'api repos/binary-companion/%s/dispatches -f event_type=library-released -f client_payload[library]=calendar-connectors -f client_payload[version]=1.2.3' "$1"
}

# N1. The dependent succeeds: exactly one dispatch to timetug-shared with the right payload.
run_notify ""
[ "$NOTIFY_STATUS" = 0 ] || fail "the notify dispatch step failed against the stub gh"
[ "$(cat "$NOTIFY_CALLS")" = "$(dispatch_call timetug-shared)" ] ||
  fail "the notify dispatch made the wrong calls: $(cat "$NOTIFY_CALLS")"

# N2. A failing dispatch must still fail the job.
run_notify timetug-shared
[ "$NOTIFY_STATUS" != 0 ] || fail "notify: a failed dispatch to timetug-shared did not fail the step"
[ "$(cat "$NOTIFY_CALLS")" = "$(dispatch_call timetug-shared)" ] ||
  fail "notify: with timetug-shared failing, it must still be tried: $(cat "$NOTIFY_CALLS")"

# N3. A dispatch to a removed dependent must not be made any more: with the stub armed to fail for
# timetug (exact path match), the step must still succeed and make only the timetug-shared dispatch.
: > "$NOTIFY_CALLS"; NOTIFY_STATUS=0
NOTIFY_FAIL_FOR=timetug PATH="$T/notify-bin:$PATH" VERSION=1.2.3 GH_TOKEN=unused \
  "$STEP_SHELL" -e "$T/notify.sh" >/dev/null 2>&1 || NOTIFY_STATUS=$?
[ "$(cat "$NOTIFY_CALLS")" = "$(dispatch_call timetug-shared)" ] ||
  fail "notify: the dispatch to timetug was not the only one: $(cat "$NOTIFY_CALLS")"
[ "$NOTIFY_STATUS" = 0 ] || fail "notify: the step failed as if a dispatch to timetug had been made: $(cat "$NOTIFY_CALLS")"

# --- a stub gh: logs every call, answers /commits/<sha>/pulls from $STUB/labels/<sha> ---
mkdir -p "$T/bin"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB/calls"
[ ! -e "$STUB/fail" ] || { echo "gh: HTTP 502" >&2; exit 1; }
case "$*" in
  "api repos/o/r/commits/"*"/pulls --jq [.[].labels[].name] | join(\",\")") ;;
  *) echo "stub gh: unexpected call: $*" >&2; exit 99 ;;
esac
sha="${2#repos/o/r/commits/}"; sha="${sha%/pulls}"
if [ -f "$STUB/labels/$sha" ]; then cat "$STUB/labels/$sha"; fi
echo
STUB
chmod +x "$T/bin/gh"

# --- scenario helpers ---
n=0
new_repo() {
  n=$((n + 1)); R="$T/repo$n"; STUB="$T/stub$n"; export STUB
  mkdir -p "$R/scripts/release" "$STUB/labels"
  git -C "$R" init -q -b main
  for kv in user.name=t user.email=t@example.com commit.gpgsign=false tag.gpgsign=false; do
    git -C "$R" config "${kv%%=*}" "${kv#*=}"
  done
  cp "$ROOT/scripts/release/next-version.sh" "$R/scripts/release/"
  commit base
}
commit() { echo "$1" >> "$R/file"; git -C "$R" add -A; git -C "$R" commit -q -m "$1"; }
tag() { git -C "$R" tag "$@"; }
label() { printf '%s' "$2" > "$STUB/labels/$(git -C "$R" rev-parse "$1")"; } # label <rev> <labels>

# run_step <override>: sets STATUS, OUT (the GITHUB_OUTPUT file) and CALLS (gh invocations).
run_step() {
  STATUS=0; OUT="$STUB/output"; : > "$OUT"
  (cd "$R" && PATH="$T/bin:$PATH" GITHUB_OUTPUT="$OUT" GH_TOKEN=unused REPO=o/r \
     SHA="$(git rev-parse HEAD)" OVERRIDE="${1-}" "$STEP_SHELL" "$T/step.sh") >"$STUB/stdout" 2>"$STUB/stderr" || STATUS=$?
  CALLS=0; [ ! -f "$STUB/calls" ] || CALLS="$(wc -l < "$STUB/calls" | tr -d ' ')"
}
# check <case> <exit: N or "nonzero"> <output: "version=X" | "none"> <gh calls>
check() {
  local name="$1" want_status="$2" want_out="$3" want_calls="$4" got
  if [ "$want_status" = nonzero ]; then
    [ "$STATUS" != 0 ] || fail "$name: exit 0, wanted a failure"
  else
    [ "$STATUS" = "$want_status" ] || { cat "$STUB/stderr" >&2; fail "$name: exit $STATUS, wanted $want_status"; }
  fi
  got="$(grep '^version=' "$OUT" || true)"
  if [ "$want_out" = none ]; then
    [ -z "$got" ] || fail "$name: wrote '$got', wanted no version output"
  else
    [ "$got" = "$want_out" ] || fail "$name: wrote '$got', wanted '$want_out'"
  fi
  [ "$CALLS" = "$want_calls" ] || fail "$name: $CALLS gh call(s), wanted $want_calls"
}

# 1. No X.Y.Z tag and no override: the exit-3 path. Nothing is released and the API is not called.
new_repo; commit one; run_step ""
check "no tag" 0 "version=" 0
grep -q '^::notice::' "$STUB/stdout" || fail "no tag: no ::notice:: explaining the skip"
# ...even when there are other tags that are not versions.
new_repo; tag v1.0.0; tag 1.0.0-rc1; tag 1.0; commit one; run_step ""
check "only non-version tags" 0 "version=" 0

# 2. The pushed SHA already carries a version tag and no override: skip (a re-run, or a blank dispatch).
new_repo; commit one; tag 1.0.0; run_step ""
check "tag at HEAD" 0 "version=" 0
grep -q '^::notice::' "$STUB/stdout" || fail "tag at HEAD: no ::notice:: explaining the skip"
new_repo; commit one; tag 1.0.0; tag v9.9.9; run_step ""
check "tag at HEAD plus a non-version tag" 0 "version=" 0
# A non-version tag at HEAD is not a release.
new_repo; tag 1.0.0; commit one; tag v2.0.0; run_step ""
check "non-version tag at HEAD" 0 "version=1.0.1" 1

# 3. A tag behind HEAD: the labels of EVERY commit in latest..SHA are united and the highest wins.
new_repo; tag 1.0.0; commit one; commit two; run_step ""
check "two unlabelled commits" 0 "version=1.0.1" 2
new_repo; tag 1.0.0; commit one; commit two
label HEAD~1 "bug"; label HEAD "semver:minor"; run_step ""
check "minor on the newest" 0 "version=1.1.0" 2
new_repo; tag 1.0.0; commit one; commit two
label HEAD~1 "semver:major"; label HEAD "semver:minor,docs"; run_step ""
check "major on a replaced run" 0 "version=2.0.0" 2
new_repo; tag 1.0.0; commit one; commit two
label HEAD "semver:major"; label HEAD~1 "semver:minor"; run_step ""
check "major on the newest" 0 "version=2.0.0" 2
new_repo; tag 1.0.0; commit one; run_step ""
check "single commit" 0 "version=1.0.1" 1
grep -q "commits/$(git -C "$R" rev-parse HEAD)/pulls" "$STUB/calls" || fail "single commit: the API was not asked about HEAD"
# Only commits after the tag are asked about, never the tagged commit or its ancestors.
new_repo; commit before; tag 1.0.0; commit one; run_step ""
grep -q "commits/$(git -C "$R" rev-parse HEAD~1)/" "$STUB/calls" && fail "the tagged commit was asked about"
# The newest of several version tags is the base (version sort, not text sort).
new_repo; tag 1.9.0; commit one; tag 1.10.0; commit two; label HEAD "semver:minor"; run_step ""
check "version sort" 0 "version=1.11.0" 1

# 4. An override wins, without any API call, and is allowed on a tagged commit (recovery).
new_repo; tag 1.0.0; commit one; commit two; run_step "3.0.0"
check "override" 0 "version=3.0.0" 0
new_repo; commit one; run_step "1.0.0"
check "first release by override" 0 "version=1.0.0" 0
new_repo; commit one; tag 1.0.0; run_step "1.0.1"
check "override on a tagged commit" 0 "version=1.0.1" 0

# 5. A malformed override fails the step and writes no version.
new_repo; tag 1.0.0; commit one; run_step "v1.0.1"
check "malformed override" 2 none 0
new_repo; commit one; run_step "1.0"
check "malformed override, no tag" 2 none 0

# 6. An API failure fails the step; it never falls back to a patch release.
new_repo; tag 1.0.0; commit one; commit two; : > "$STUB/fail"; run_step ""
check "API failure" nonzero none 1

# 7. Only tags reachable from the pushed SHA count: a tag on unrelated history is no base, so nothing
# is released and the API is not called.
new_repo; tag 1.0.0; git -C "$R" checkout -q --orphan other; commit island; run_step ""
check "unrelated history" 0 "version=" 0

# 8. A higher tag that is NOT an ancestor of the pushed SHA (a hand-made tag on a side branch) is
# ignored: the version comes from the highest REACHABLE tag, and only its commits are asked about.
new_repo; tag 1.0.0
git -C "$R" checkout -q -b side; commit sidework; tag 2.0.0; git -C "$R" checkout -q main
commit one; run_step ""
check "side-branch tag ignored" 0 "version=1.0.1" 1
grep -q "commits/$(git -C "$R" rev-parse HEAD)/pulls" "$STUB/calls" || fail "side-branch tag: the API was not asked about HEAD"
grep -q "commits/$(git -C "$R" rev-parse side)/" "$STUB/calls" && fail "side-branch tag: the side commit was asked about"
# ...and the labels still raise the bump from the reachable tag.
new_repo; tag 1.4.0
git -C "$R" checkout -q -b side; commit sidework; tag 3.0.0; git -C "$R" checkout -q main
commit one; label HEAD "semver:minor"; run_step ""
check "side-branch tag, minor label" 0 "version=1.5.0" 1
# A side-branch tag that is LOWER than the reachable one changes nothing either.
new_repo; commit a; tag 1.2.0
git -C "$R" checkout -q -b side HEAD~1; commit sidework; tag 1.1.0; git -C "$R" checkout -q main
commit one; run_step ""
check "lower side-branch tag" 0 "version=1.2.1" 1
# A reachable tag that is not strict X.Y.Z (a pre-release) is not the base.
new_repo; tag 1.0.0; commit one; tag 1.1.0-rc1; commit two; run_step ""
check "reachable pre-release tag" 0 "version=1.0.1" 2

# --- the prerelease version step (v2 only) ---
# run_pre <ref> <prerelease> [sha-rev]: runs the step in the current $R; sets STATUS and OUT.
run_pre() {
  STATUS=0; OUT="$STUB/output"; : > "$OUT"
  (cd "$R" && GITHUB_OUTPUT="$OUT" REF="$1" PRERELEASE="$2" SHA="$(git rev-parse "${3-HEAD}")" \
     "$STEP_SHELL" -e "$T/prerelease.sh") >"$STUB/stdout" 2>"$STUB/stderr" || STATUS=$?
}
pre_check() { # pre_check <case> <exit: 0|nonzero> <output line or none>
  local name="$1" want_status="$2" want_out="$3" got
  if [ "$want_status" = nonzero ]; then [ "$STATUS" != 0 ] || fail "$name: exit 0, wanted a failure"
  else [ "$STATUS" = 0 ] || { cat "$STUB/stderr" "$STUB/stdout" >&2; fail "$name: exit $STATUS, wanted 0"; }; fi
  got="$(grep '^version=' "$OUT" || true)"
  if [ "$want_out" = none ]; then [ -z "$got" ] || fail "$name: wrote '$got', wanted none"
  else [ "$got" = "$want_out" ] || fail "$name: wrote '$got', wanted '$want_out'"; fi
}
# P1. On v2 the version is 2.0.0-<prerelease>, with no API call and whatever 1.x tags exist.
new_repo; tag 1.2.1; commit one; run_pre refs/heads/v2 alpha.1
pre_check "prerelease on v2" 0 "version=2.0.0-alpha.1"
[ ! -f "$STUB/calls" ] || fail "the prerelease step called gh"
# P2. Any other ref is refused with an error and no version.
for ref in refs/heads/main refs/heads/v3 refs/tags/2.0.0 refs/heads/v2-feature; do
  new_repo; commit one; run_pre "$ref" alpha.1
  pre_check "prerelease on $ref" nonzero none
  grep -q '^::error::' "$STUB/stdout" || fail "prerelease on $ref: no ::error::"
done
# P3. A malformed prerelease fails and writes nothing.
for bad in "" "alpha..1" "alpha 1" "01" 'a$(id)' "*" "alpha+x"; do
  new_repo; commit one; run_pre refs/heads/v2 "$bad"
  pre_check "malformed prerelease '$bad'" nonzero none
done
# P4. A tag of that name on another commit is refused (tags are immutable); on this commit it is a re-run and passes.
new_repo; commit one; tag 2.0.0-alpha.1; commit two; run_pre refs/heads/v2 alpha.1
pre_check "tag on another commit" nonzero none
grep -q '^::error::' "$STUB/stdout" || fail "tag on another commit: no ::error::"
new_repo; commit one; tag 2.0.0-alpha.1; run_pre refs/heads/v2 alpha.1
pre_check "re-run on the tagged commit" 0 "version=2.0.0-alpha.1"
# P5. Another prerelease name is free even when one exists.
new_repo; commit one; tag 2.0.0-alpha.1; commit two; run_pre refs/heads/v2 alpha.2
pre_check "next prerelease" 0 "version=2.0.0-alpha.2"
# P6. A prerelease tag is not a release: the regular step ignores it as a base and as a tag at HEAD.
new_repo; tag 1.0.0; commit one; tag 2.0.0-alpha.1; run_step ""
check "prerelease tag at HEAD is not a release tag" 0 "version=1.0.1" 1
commitf() { echo "$1" > "$R/$1"; git -C "$R" add -A; git -C "$R" commit -q -m "$1"; } # a commit on its own file: branches merge cleanly
# P7. The cutover: v2 (Rust, tagged 2.0.0-alpha.1 and .2) is merged into main (Swift, latest tag 1.8.4) with
# semver:major. The base is 1.8.4, the prerelease tags are ignored, and the release is 2.0.0.
new_repo; tag 1.8.3
git -C "$R" checkout -q -b v2; commitf rust1; tag 2.0.0-alpha.1; commitf rust2; tag 2.0.0-alpha.2
git -C "$R" checkout -q main; commitf swift-fix; tag 1.8.4
git -C "$R" merge -q --no-ff -m "2.0.0: the library in Rust" v2 || fail "P7: the merge of v2 failed"
label HEAD "semver:major"; run_step ""
check "cutover merge with semver:major" 0 "version=2.0.0" "$(git -C "$R" rev-list --count 1.8.4..HEAD)"
# ...and without the label the same merge would be a patch of 1.8.4, never a version taken from a prerelease tag.
new_repo; tag 1.8.3
git -C "$R" checkout -q -b v2; commitf rust1; tag 2.0.0-alpha.1
git -C "$R" checkout -q main; commitf swift-fix; tag 1.8.4
git -C "$R" merge -q --no-ff -m "merge v2" v2 || fail "P7: the second merge of v2 failed"
run_step ""
check "cutover merge without a label" 0 "version=1.8.5" "$(git -C "$R" rev-list --count 1.8.4..HEAD)"

echo PASS
