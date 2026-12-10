import importlib.util
import io
import json
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / 'check-test-count.py'
SPEC = importlib.util.spec_from_file_location('check_test_count', SCRIPT)
check_test_count = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check_test_count)


class TestCountTests(unittest.TestCase):
    def run_check(self, floors, listings):
        metadata = {
            'workspace_members': list(listings),
            'packages': [{'id': name, 'name': name} for name in listings]
                        + [{'id': 'dependency', 'name': 'dependency'}],
        }

        def cargo(command, **kwargs):
            self.assertEqual(command[0], 'cargo')
            self.assertTrue(kwargs['check'])
            if command[1] == 'metadata':
                self.assertIn('--locked', command)
                return subprocess.CompletedProcess(command, 0, stdout=json.dumps(metadata))
            self.assertEqual(command[1:4], ['test', '--locked', '-p'])
            self.assertEqual(command[5:], ['--', '--list', '--format', 'terse'])
            listing = listings[command[4]]
            if listing is None:
                raise subprocess.CalledProcessError(1, command)
            return subprocess.CompletedProcess(command, 0, stdout=listing)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            floor_file = root / 'scripts/ci/rust-test-floors.json'
            floor_file.parent.mkdir(parents=True)
            floor_file.write_text(json.dumps(floors))
            output = io.StringIO()
            with patch.object(check_test_count.subprocess, 'run', side_effect=cargo):
                with redirect_stdout(output), redirect_stderr(output):
                    status = check_test_count.main(root)
        return status, output.getvalue()

    def test_meeting_or_exceeding_floors_passes_including_zero_test_crates(self):
        status, output = self.run_check(
            {'core': 1, 'bridge': 1, 'support': 0},
            {'core': 'unit::parse: test\nexamples.rs - example (line 5): test\n',
             'bridge': 'integration::connect: test\n', 'support': ''},
        )
        self.assertEqual(status, 0, output)
        self.assertIn('core: 2 tests (floor 1)', output)
        self.assertIn('support: 0 tests (floor 0)', output)

    def test_regression_fails_even_when_another_crate_gains_tests(self):
        status, output = self.run_check(
            {'core': 2, 'bridge': 1},
            {'core': 'unit::parse: test\nbench: benchmark\n',
             'bridge': 'integration::connect: test\nunit::more: test\n'},
        )
        self.assertEqual(status, 1, output)
        self.assertIn('core: 1 tests (floor 2)', output)

    def test_missing_or_obsolete_floor_fails(self):
        status, output = self.run_check({'old': 1}, {'new': 'unit: test\n'})
        self.assertEqual(status, 1, output)
        self.assertIn('missing floors: new', output)
        self.assertIn('obsolete floors: old', output)

    def test_failed_cargo_listing_fails_even_with_a_zero_floor(self):
        status, output = self.run_check({'support': 0}, {'support': None})
        self.assertEqual(status, 1, output)
        self.assertIn('support', output)

    def test_invalid_floor_fails(self):
        for floor in (-1, True, '1'):
            with self.subTest(floor=floor):
                status, output = self.run_check({'core': floor}, {'core': 'unit: test\n'})
                self.assertEqual(status, 1, output)
                self.assertIn('non-negative integer', output)
