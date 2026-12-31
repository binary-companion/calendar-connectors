#!/usr/bin/env bash
# Tests the "Compute the version" step of .github/workflows/release.yml, the docs-only push gate
# (preflight job, publish condition, concurrency queue) and pins the shape of the workflow's notify
# job (the dispatch to the dependent, timetug-shared).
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
document = yaml.safe_load(open(workflow))
jobs = document['jobs']
job = jobs['publish']
def check(condition, message):
    if not condition:
        sys.exit(f'FAIL: {workflow}: {message}')
triggers = document.get(True, document.get('on')) or {}
check(triggers.get('push') == {'branches': ['main']}, "the push trigger must stay exactly the branch main")
check(job.get('needs') in ('preflight', ['preflight']), "job publish must need exactly the preflight job")
# !cancelled() overrides the implicit success(): a manual dispatch skips preflight. Only a successful,
# affirmative push classification may take the push branch; a dispatch on main without a prerelease is
# never gated (that is the recovery path), and a dispatch on any other ref still does not release.
condition = ' '.join(job.get('if', '').split())
check(condition == "${{ !cancelled() && ( "
                       "(github.event_name == 'push' && github.ref == 'refs/heads/main' && "
                       "needs.preflight.result == 'success' && needs.preflight.outputs.classification == 'not-docs-only') || "
                       "(github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main' && inputs.prerelease == '') "
                       ") }}",
      f"job publish must release a non-docs push and any main dispatch without a prerelease, and nothing else (got {condition!r})")
# The v2 prerelease path is a separate job with no needs: a skipped publish must not gate it.
check('prerelease' in jobs and 'needs' not in jobs['prerelease'],
      "job prerelease must not need publish or preflight (the manual prerelease path stays ungated)")
check(document.get('concurrency') == {'group': 'release', 'cancel-in-progress': False, 'queue': 'max'},
      "the release concurrency group must keep cancel-in-progress: false and add queue: max, so a docs push "
      "no longer replaces a pending code release (and its semver labels)")
check(job.get('environment') == 'publish', "job publish must use the publish environment")
names = [step.get('name') for step in job['steps']]
gate_name, tag_name, create_name = 'Wait for the platform CI jobs', 'Tag the release commit', 'Create the release'
check(gate_name in names and tag_name in names and create_name in names
      and names.index(gate_name) < names.index(tag_name) < names.index(create_name),
      "job publish must wait for the platform CI jobs before it tags the release commit and creates the release")
waiting = next((step for step in job['steps'] if step.get('name') == gate_name), {})
check(waiting.get('run') == 'scripts/release/wait-for-platform-ci.py' and 'continue-on-error' not in waiting
      and waiting.get('if') == "steps.version.outputs.version != ''",
      "the platform CI wait must run the gate script for every release and fail the job when it fails")
check(job.get('permissions', {}).get('actions') == 'read', "job publish needs actions: read to see the CI jobs")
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

# --- the preflight job: pinned shape, then its classify step executed in a throwaway repository ---
"$PYTHON" - "$WORKFLOW" "$T/classify.sh" <<'PY'
import re, sys, yaml
workflow, script = sys.argv[1:]
document = yaml.safe_load(open(workflow))
jobs = document['jobs']
def check(condition, message):
    if not condition:
        sys.exit(f'FAIL: {workflow}: preflight: {message}')
check('preflight' in jobs, "job preflight must exist")
job = jobs['preflight']
# Manual dispatches (recovery and the v2 prerelease) are never gated by the preflight.
check(job.get('if') == "github.event_name == 'push'", "job preflight must run on pushes only")
check('environment' not in job, "job preflight must not use an environment")
check(job.get('permissions') == {'contents': 'read'}, "job preflight must have only contents: read")
check(job.get('outputs') == {'classification': '${{ steps.classify.outputs.classification }}'},
      "job preflight must output only the classification of its classify step")
checkout = [s for s in job['steps'] if str(s.get('uses', '')).startswith('actions/checkout@')]
check(len(checkout) == 1, "job preflight must have exactly one checkout step")
check(re.search(r'@[0-9a-f]{40}$', checkout[0]['uses'].split()[0]), "checkout must be pinned to a commit SHA")
check(checkout[0].get('with') == {'fetch-depth': 0, 'persist-credentials': False},
      "checkout must fetch the full history (fetch-depth: 0) and not persist credentials")
classify = [s for s in job['steps'] if s.get('id') == 'classify']
check(len(classify) == 1, "job preflight must have exactly one step with id: classify")
check(classify[0].get('env') == {'BEFORE': '${{ github.event.before }}',
                                 'AFTER': '${{ github.event.after }}'},
      "the classify step env must be exactly the push event's before and after")
check('${{' not in classify[0]['run'], "the classify script must not contain ${{ }} (the SHAs only reach it through env)")
check('python3 scripts/ci/classify-push.py -- "$BEFORE" "$AFTER"' in classify[0]['run'],
      "the classify script must run the repository's classify-push.py on both endpoints")
open(script, 'w').write(classify[0]['run'])
PY

# run_classify <before> <after>: sets CLASSIFY_STATUS and CLASSIFICATION, in a scratch repo holding
# the real classifier and the caller's history. The step runs under `bash -e`, as the runner does.
classify_repo() { # classify_repo <name>: fresh repository in $C with a base commit
  C="$T/classify-$1"; CLASSIFY_BIN="$T/classify-bin"; export CLASSIFY_BIN
  mkdir -p "$C/scripts/ci" "$CLASSIFY_BIN"
  cp "$ROOT/scripts/ci/classify-push.py" "$C/scripts/ci/"
  cp "$T/classify.sh" "$C/classify.sh"
  git -C "$C" init -q -b main
  for kv in user.name=t user.email=t@example.com commit.gpgsign=false; do
    git -C "$C" config "${kv%%=*}" "${kv#*=}"
  done
  C_BASE="$(classify_commit README.md)"
}
classify_commit() { # classify_commit <file>: appends and commits, prints the new SHA
  mkdir -p "$C/$(dirname "$1")"
  printf 'changed\n' >> "$C/$1"; git -C "$C" add -A; git -C "$C" commit -q -m "$1"; git -C "$C" rev-parse HEAD
}
run_classify() {
  CLASSIFY_STATUS=0; CLASSIFICATION=""; OUT="$T/classify-output"; : > "$OUT"
  (cd "$C" && GITHUB_OUTPUT="$OUT" BEFORE="$1" AFTER="$2" "$STEP_SHELL" -e classify.sh) \
    >"$T/classify-stdout" 2>"$T/classify-stderr" || CLASSIFY_STATUS=$?
  CLASSIFICATION="$(grep '^classification=' "$OUT" | cut -d= -f2- || true)"
}
classify_check() { # classify_check <case> <before> <after> <expected>
  local name="$1" before="$2" after="$3" expected="$4"
  run_classify "$before" "$after"
  [ "$CLASSIFY_STATUS" = 0 ] || { cat "$T/classify-stderr" >&2; fail "$name: exit $CLASSIFY_STATUS"; }
  [ "$CLASSIFICATION" = "$expected" ] || fail "$name: classification '$CLASSIFICATION', wanted '$expected'"
}

# F1. Only documentation changes: docs-only. README.md and ordinary docs/**/*.md count.
classify_repo docs
# Prev is the last commit; each comparison is between two consecutive commits, so an earlier
# non-docs commit cannot mask the classification of a later one.
prev="$C_BASE"
step_commit() { # step_commit <file>: commits, compares prev..new, then makes the new commit prev
  local sha; sha="$(classify_commit "$1")"
  classify_check "$1" "$prev" "$sha" "${2-not-docs-only}"
  prev="$sha"
}
step_commit docs/host-http-contract.md docs-only
step_commit README.md docs-only
step_commit docs/history/rust-port/README.md docs-only
step_commit docs/history/rust-port/test-parity.md docs-only
step_commit docs/superpowers/plans/2026-10-06-calendar-connectors-phase6-ical-link.md docs-only
# F2. Code in the push, even with docs: not docs-only. The whole push is compared, not the last commit.
code="$(classify_commit crates/calendar-core/src/lib.rs)"
classify_check "code only" "$C_BASE" "$code" not-docs-only
classify_check "docs and code" "$prev" "$code" not-docs-only
prev="$code"
# F3. Build and test inputs under docs/ are not documentation here: api.md is include_str! by the
# example tests, and a non-Markdown file such as the Swift test baseline never is.
step_commit docs/api.md
step_commit docs/history/rust-port/swift-tests-baseline.txt
# F4. Legal, workflow and template files release as usual.
step_commit LICENSE
step_commit .github/workflows/release.yml
step_commit .github/pull_request_template.md
# F5. Empty and unusable endpoints take the normal release path.
classify_check "empty diff" "$C_BASE" "$C_BASE" not-docs-only
classify_check "zero before" "$(printf '0%.0s' {1..40})" "$prev" not-docs-only
classify_check "unknown endpoint" "$(printf 'f%.0s' {1..40})" "$prev" not-docs-only
classify_check "option injection" "--help" "$prev" not-docs-only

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
check(job.get('if'), "job notify must have an if condition")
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
check(token.get('uses') == 'actions/create-github-app-token@acaece7d8da19e4b5d04e168913c70a76932682e',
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

# --- regression: notify must run for a workflow_dispatch recovery release ---
# GitHub applies a default success() to a job-level if that calls no status function, and that
# success() is false when any job in the dependency chain was skipped (actions/runner#2205). A
# workflow_dispatch skips preflight while publish still runs (its if uses !cancelled()), so without
# a status function notify is skipped even after a successful recovery release. Model the rule on
# the real conditions and check the scenarios.
STATUS = re.compile(r'\b(success|failure|cancelled|always)\s*\(')
TOKEN = re.compile(
    r"\s*(?:('(?:[^']|'')*')|(==|!=|&&|\|\||!|\(|\))|"
    r"([A-Za-z_][A-Za-z0-9_-]*(?:\.[A-Za-z_][A-Za-z0-9_-]*)*))")
def to_python(expression):
    expression = str(expression).strip()
    wrapped = re.fullmatch(r'\$\{\{(.*)\}\}', expression, re.S)
    if wrapped:
        expression = wrapped.group(1)
    out, pos = [], 0
    while True:
        while pos < len(expression) and expression[pos].isspace():
            pos += 1
        if pos >= len(expression):
            return ' '.join(out)
        match = TOKEN.match(expression, pos)
        if not match:
            sys.exit(f'FAIL: {workflow}: notify: cannot parse condition {expression!r} at {expression[pos:]!r}')
        pos = match.end()
        if match.group(1) is not None:
            out.append(repr(match.group(1)[1:-1].replace("''", "'")))
        elif match.group(2) is not None:
            out.append({'&&': 'and', '||': 'or', '!': 'not'}.get(match.group(2), match.group(2)))
        elif pos < len(expression) and expression[pos] == '(':
            out.append(match.group(3))  # a function call keeps its name
        elif match.group(3) in ('true', 'false'):
            out.append(match.group(3).capitalize())
        elif match.group(3) == 'null':
            out.append('None')
        else:
            out.append(f'lookup({match.group(3)!r})')

def dependency_chain(start):
    chain, todo = set(), [start]
    while todo:
        needs = jobs[todo.pop()].get('needs', [])
        for need in ([needs] if isinstance(needs, str) else needs):
            if need not in chain:
                chain.add(need)
                todo.append(need)
    return chain

def notify_runs(event, preflight, publish, version, prerelease=''):
    results = {'preflight': preflight, 'publish': publish}
    outputs = {'publish': {'version': version} if version else {}}
    chain = dependency_chain('notify')
    context = {'github': {'event_name': event, 'ref': 'refs/heads/main'},
               'inputs': {'version': version, 'prerelease': prerelease},
               'needs': {name: {'result': results.get(name), 'outputs': outputs.get(name, {})}
                         for name in chain}}
    def lookup(path):
        value = context
        for part in path.split('.'):
            value = value.get(part) if isinstance(value, dict) else None
        return '' if value is None else value
    status = {
        'success': lambda: all(results.get(name) == 'success' for name in chain),
        'failure': lambda: any(results.get(name) == 'failure' for name in chain),
        'cancelled': lambda: False,
        'always': lambda: True,
        'lookup': lookup,
    }
    expression = str(job.get('if'))
    value = eval(to_python(expression), {'__builtins__': {}}, status)
    return bool(value) if STATUS.search(expression) else status['success']() and bool(value)

# The regression: a recovery dispatch skips preflight; notify must still run for the released version.
# Without a status function in the condition, the default success() sees the skipped preflight job
# in publish's dependency chain and skips notify.
check(notify_runs('workflow_dispatch', 'skipped', 'success', '3.2.8'),
      "job notify must run for a workflow_dispatch recovery release (preflight skipped, publish succeeded); "
      "keep a status function such as !cancelled() in its if so the default success() does not skip it")
# A normal push release still notifies.
check(notify_runs('push', 'success', 'success', '3.2.8'), "job notify must run for a normal push release")
# Nothing released: docs-only push, a dispatch that released nothing, a failed publish, a prerelease dispatch.
check(not notify_runs('push', 'success', 'skipped', ''),
      "job notify must not run when publish was skipped (docs-only push)")
check(not notify_runs('workflow_dispatch', 'skipped', 'success', ''),
      "job notify must not run when publish released no version")
check(not notify_runs('push', 'success', 'failure', ''),
      "job notify must not run when publish failed")
check(not notify_runs('workflow_dispatch', 'skipped', 'skipped', '', 'alpha.1'),
      "job notify must not run for a prerelease dispatch")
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
  cp "$ROOT/scripts/release/next-version.sh" "$ROOT/scripts/release/release-tags.py" "$R/scripts/release/"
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

# A failed run rerun after a later commit was released: its old history does not show that release, so without a check
# it computes that version again, or a lower one, and publishes old code. Nothing is released.
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"; commit two; tag 1.0.1
git -C "$R" checkout -q "$old"; run_step ""
check "rerun older than a release" 0 "version=" 0
grep -q '^::notice::1.0.1 ' "$STUB/stdout" || fail "rerun older than a release: the notice does not name 1.0.1"
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"; commit two; tag 1.1.0
git -C "$R" checkout -q "$old"; run_step ""
check "rerun older than a minor release" 0 "version=" 0
# ...also when the old run was a dispatch with a version,
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"; commit two; tag 1.0.2
git -C "$R" checkout -q "$old"; run_step "1.0.1"
check "rerun of an override older than a release" 0 "version=" 0
# ...while a later tag that is not a version does not count.
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"; commit two; tag 2.0.0-alpha.1
git -C "$R" checkout -q "$old"; run_step ""
check "a later prerelease tag does not count" 0 "version=1.0.1" 1
# ...and a version tag on a side branch that never reached main does not count either.
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"
git -C "$R" checkout -q -b side; commit on-side; tag 9.0.0
git -C "$R" checkout -q main; commit two
git -C "$R" checkout -q "$old"; run_step ""
check "a side-branch tag does not stop a rerun" 0 "version=1.0.1" 1

# The latest tag sits on a release commit, off the branch: the next version follows it, and a re-run of its source
# commit releases nothing.
release_commit() { # release_commit <version>: tags a stamped commit on top of HEAD and returns to main
  git -C "$R" checkout -q --detach
  echo "version = \"$1\"" > "$R/Cargo.toml"; git -C "$R" add -A; git -C "$R" commit -q -m "Release $1"
  tag "$1"; git -C "$R" checkout -q main
}
new_repo; tag 1.0.0; commit one; release_commit 1.0.1; commit two; run_step ""
check "latest tag on a release commit" 0 "version=1.0.2" 1
new_repo; tag 1.0.0; commit one; release_commit 1.0.1; run_step ""
check "HEAD already released through a release commit" 0 "version=" 0
# A later release through a release commit still stops a rerun of the old commit (its own release does not count).
new_repo; tag 1.0.0; commit one; old="$(git -C "$R" rev-parse HEAD)"; release_commit 1.0.1; commit two; release_commit 1.1.0
git -C "$R" checkout -q "$old"; run_step ""
check "rerun older than a release commit" 0 "version=" 0
grep -q '^::notice::1.1.0 ' "$STUB/stdout" || fail "rerun older than a release commit: the notice does not name 1.1.0"
# ...and a dispatch with the version of a commit whose tag exists (but release missing) can still recover it.
new_repo; tag 1.0.0; commit one; release_commit 1.0.1; run_step "1.0.1"
check "override recovery through a release commit" 0 "version=1.0.1" 0

# The release is made from the release commit: wait for CI, then tag, then a release that requires that tag; the
# signed source archive is cut from the tag, so it carries the stamped version.
"$PYTHON" - "$WORKFLOW" <<'PY'
import sys, yaml
steps = yaml.safe_load(open(sys.argv[1]))['jobs']['publish']['steps']
names = [step.get('name') for step in steps]
tag_i, release_i = names.index('Tag the release commit'), names.index('Create the release')
assert names.index('Wait for the platform CI jobs') < tag_i and release_i == tag_i + 1, \
    f'publish must wait for CI, tag the release commit, then create the release: {names}'
tag, release = steps[tag_i], steps[release_i]
assert tag['if'] == release['if'] == "steps.version.outputs.version != ''", 'both steps run only when there is a version'
assert tag['run'] == 'scripts/release/tag-release-commit.sh "$VERSION" "$SHA" Cargo.toml Cargo.lock', tag['run']
assert 'gh release view "$VERSION"' in release['run'], release['run']
assert 'gh release create "$VERSION" --verify-tag --title "$VERSION" --generate-notes' in release['run'], release['run']
assert release['run'].index('gh release view "$VERSION"') < release['run'].index('gh release create "$VERSION"'), \
    f'Create the release must keep an existing release for recovery: {release["run"]}'
archive = next(s for s in steps if s.get('name') == 'Build the source archive and checksum manifest')
assert 'git archive' in archive['run'] and '"refs/tags/$VERSION"' in archive['run'], archive['run']
PY

# Regression: tag-release-commit.sh makes the tag on GitHub after checkout, so the new tag exists only on
# origin. The archive step must fetch that tag before git archive, or a real release fails before signing.
"$PYTHON" - "$WORKFLOW" "$T/archive-step.sh" <<'PY'
import sys, yaml
steps = yaml.safe_load(open(sys.argv[1]))['jobs']['publish']['steps']
archive = next(s for s in steps if s.get('name') == 'Build the source archive and checksum manifest')
open(sys.argv[2], 'w').write(archive['run'])
PY
A="$T/archive-regression"
mkdir -p "$A"
git init -q --bare "$A/origin.git"
git init -q -b main "$A/checkout"
for repo in "$A/checkout"; do
  git -C "$repo" config user.name test
  git -C "$repo" config user.email test@example.com
  git -C "$repo" config commit.gpgsign false
  git -C "$repo" config tag.gpgsign false
done
git -C "$A/checkout" remote add origin "$A/origin.git"
printf 'version = "0.0.0"\n' > "$A/checkout/Cargo.toml"
printf '[[package]]\nname = "solo"\nversion = "0.0.0"\n' > "$A/checkout/Cargo.lock"
git -C "$A/checkout" add -A
git -C "$A/checkout" commit -q -m base
git -C "$A/checkout" push -q origin main
# Another clone writes the stamped release commit and pushes its tag after the checkout already exists.
git clone -q --branch main "$A/origin.git" "$A/maker"
git -C "$A/maker" config user.name test
git -C "$A/maker" config user.email test@example.com
git -C "$A/maker" config commit.gpgsign false
git -C "$A/maker" config tag.gpgsign false
printf 'version = "1.2.3"\n' > "$A/maker/Cargo.toml"
printf '[[package]]\nname = "solo"\nversion = "1.2.3"\n' > "$A/maker/Cargo.lock"
git -C "$A/maker" add -A
git -C "$A/maker" commit -q -m 'Release 1.2.3'
git -C "$A/maker" tag 1.2.3
git -C "$A/maker" push -q origin refs/tags/1.2.3
! git -C "$A/checkout" rev-parse -q --verify refs/tags/1.2.3 >/dev/null ||
  fail "archive regression: the checkout must start without the new tag"
ARCHIVE_STATUS=0
(cd "$A/checkout" && VERSION=1.2.3 "$STEP_SHELL" -e "$T/archive-step.sh") >"$A/stdout" 2>"$A/stderr" || ARCHIVE_STATUS=$?
[ "$ARCHIVE_STATUS" = 0 ] || { cat "$A/stderr" "$A/stdout" >&2; fail "archive step failed for a tag created on GitHub after checkout"; }
[ "$(git -C "$A/checkout" rev-parse refs/tags/1.2.3)" = "$(git -C "$A/maker" rev-parse refs/tags/1.2.3)" ] ||
  fail "archive step did not fetch the new release tag"
archive="$A/checkout/dist/calendar-connectors-1.2.3.tar.gz"
[ -f "$archive" ] || fail "archive step did not create the expected archive"
[ "$(tar -xOzf "$archive" calendar-connectors-1.2.3/Cargo.toml)" = 'version = "1.2.3"' ] ||
  fail "archive is not cut from the stamped release tag"
expected="$(sha256sum "$archive" | awk '{print $1}')"
grep -qx "$expected  calendar-connectors-1.2.3.tar.gz" "$A/checkout/dist/SHA256SUMS" ||
  fail "checksum manifest does not match the archive"

echo PASS
