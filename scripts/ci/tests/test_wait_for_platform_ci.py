import importlib.util
import unittest
from unittest import mock
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / 'release' / 'wait-for-platform-ci.py'
spec = importlib.util.spec_from_file_location('wait_for_platform_ci', SCRIPT)
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


def jobs(**overrides):
    """All platform jobs succeeded, except as overridden; None removes a job."""
    state = {name: 'success' for name in gate.PLATFORM_JOBS}
    state.update({name.replace('_', '-'): value for name, value in overrides.items()})
    return [{'name': n, 'status': 'completed' if c != 'running' else 'in_progress',
             'conclusion': c if c != 'running' else None} for n, c in state.items() if c is not None]


class Clock:
    def __init__(self):
        self.now = 0

    def __call__(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


def run(*snapshots, timeout=600):
    """Feeds one snapshot per poll; the last one repeats."""
    queue = list(snapshots)
    clock = Clock()

    def fetch():
        item = queue.pop(0) if len(queue) > 1 else queue[0]
        if isinstance(item, Exception):
            raise item
        return item

    return gate.wait(fetch, timeout=timeout, interval=60, clock=clock, sleep=clock.sleep)


class WaitForPlatformCi(unittest.TestCase):
    def test_all_platform_jobs_succeeded(self):
        self.assertIsNone(run(jobs()))

    def test_waits_for_a_run_that_has_not_appeared_and_for_running_jobs(self):
        self.assertIsNone(run([], jobs(macos='running'), jobs()))

    def test_a_cancelled_job_blocks(self):
        self.assertIn('macos: cancelled', run(jobs(macos='cancelled')))

    def test_a_failed_job_blocks_without_waiting_for_the_others(self):
        self.assertIn('linux: failure', run(jobs(linux='failure', macos='running')))

    def test_a_skipped_job_blocks(self):
        self.assertIn('rust-targets: skipped', run(jobs(rust_targets='skipped')))

    def test_a_job_that_never_appears_blocks_at_the_timeout(self):
        self.assertIn('windows-arm64', run(jobs(windows_arm64=None)))

    def test_a_failing_query_never_passes(self):
        self.assertIn('Timed out', run(RuntimeError('API down')))

    def test_a_failing_query_is_retried(self):
        self.assertIsNone(run(RuntimeError('API down'), jobs()))

    def test_a_hanging_query_is_abandoned(self):
        with mock.patch.object(gate.subprocess, 'run', return_value=mock.Mock(stdout='{}')) as ran:
            gate.gh_api('repos/o/r')
        self.assertLessEqual(ran.call_args.kwargs['timeout'], 120)

    def test_the_gate_names_every_platform_job(self):
        self.assertEqual(set(gate.PLATFORM_JOBS),
                         {'macos', 'linux', 'windows-x64', 'windows-arm64', 'rust-targets'})


if __name__ == '__main__':
    unittest.main()
