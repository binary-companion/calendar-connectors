"""Tests for .github/workflows/retry-runners.yml, including its newer-run jq filter run as the workflow runs it."""

import json
import os
import pathlib
import subprocess
import unittest

import yaml

ROOT = pathlib.Path(__file__).resolve().parents[3]
WORKFLOW = ROOT / ".github" / "workflows" / "retry-runners.yml"


def workflow():
    return yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))


def newer_filter():
    step = workflow()["jobs"]["retry"]["steps"][-1]["run"]
    return step.split("--jq '", 1)[1].split("'", 1)[0]


def run(run_id, number, sha, conclusion):
    status = "in_progress" if conclusion is None else "completed"
    return {"id": run_id, "run_number": number, "head_sha": sha, "status": status, "conclusion": conclusion}


THIS = run(100, 10, "aaa", "failure")


def newer(*others):
    """How many runs stop the retry of THIS. The API lists THIS somewhere among them, in no order we rely on."""
    counts = []
    for listed in ([*others, THIS], [THIS, *others]):
        done = subprocess.run(
            ["jq", "-r", newer_filter()],
            input=json.dumps({"workflow_runs": listed}),
            capture_output=True,
            text=True,
            check=True,
            env={**os.environ, "RUN_ID": "100", "RUN_NUMBER": "10", "HEAD_SHA": "aaa"},
        )
        counts.append(int(done.stdout))
    assert counts[0] == counts[1], counts
    return counts[0]


class NewerRunTests(unittest.TestCase):
    def test_a_finished_duplicate_of_the_same_commit_is_ignored(self):
        for conclusion in ("cancelled", "success", "failure"):
            self.assertEqual(newer(run(101, 11, "aaa", conclusion)), 0, conclusion)

    def test_a_live_duplicate_of_the_same_commit_stops_the_retry(self):
        self.assertEqual(newer(run(101, 11, "aaa", None)), 1)

    def test_a_run_of_a_later_commit_stops_the_retry_whatever_its_state(self):
        for conclusion in (None, "success", "failure", "cancelled"):
            self.assertEqual(newer(run(101, 11, "bbb", conclusion)), 1, conclusion)

    def test_a_run_of_an_earlier_commit_is_ignored(self):
        self.assertEqual(newer(run(99, 9, "zzz", "success")), 0)

    def test_skipped_runs_never_count(self):
        self.assertEqual(newer(run(101, 11, "bbb", "skipped")), 0)


class WorkflowShapeTests(unittest.TestCase):
    def test_runs_after_ci_and_release_complete(self):
        document = workflow()
        triggers = document.get(True, document.get("on"))
        self.assertEqual(triggers, {"workflow_run": {"workflows": ["CI", "Release"], "types": ["completed"]}})

    def test_retry_job_has_only_needed_permissions_and_limits_attempts(self):
        document = workflow()
        self.assertEqual(document.get("permissions"), {"actions": "write", "checks": "read"})
        self.assertEqual(list(document["jobs"]), ["retry"])
        job = document["jobs"]["retry"]
        condition = " ".join(str(job["if"]).split())
        self.assertIn("github.event.workflow_run.conclusion != 'success'", condition)
        self.assertIn("github.event.workflow_run.conclusion != 'skipped'", condition)
        self.assertIn("github.event.workflow_run.run_attempt < 4", condition)
        self.assertEqual(job["runs-on"], "ubuntu-latest")
        self.assertEqual(job["timeout-minutes"], 20)
        self.assertFalse(any(str(step.get("uses", "")).startswith("actions/checkout@") for step in job["steps"]),
                         "workflow_run must not check out code")

    def test_retries_only_lost_runner_jobs_after_ten_minutes(self):
        check, rerun = workflow()["jobs"]["retry"]["steps"]
        self.assertIn("not acquired by Runner", check["run"])
        self.assertIn(".runner_id // 0", check["run"])
        self.assertIn("check-runs/$id/annotations", check["run"])
        self.assertIn("sleep 600", rerun["run"])
        self.assertIn('gh run rerun "$RUN_ID" --failed --repo "$REPO"', rerun["run"])
        self.assertTrue(rerun["if"].startswith("steps.check.outputs.retry =="), rerun["if"])


if __name__ == "__main__":
    unittest.main()
