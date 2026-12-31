import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / 'check-dco.py'
WORKFLOW = Path(__file__).resolve().parents[3] / '.github' / 'workflows' / 'dco.yml'
DEPENDABOT_AUTHOR = 'dependabot[bot]'
DEPENDABOT_AUTHOR_EMAIL = '49699333+dependabot[bot]@users.noreply.github.com'
DEPENDABOT_TRAILER = 'Signed-off-by: dependabot[bot] <support@github.com>'


def verified_commit(oid, login=DEPENDABOT_AUTHOR, database_id=49699333, valid=True,
                    state='VALID', by_github=True, signer='web-flow'):
    return json.dumps({
        'data': {
            'repository': {
                'object': {
                    'oid': oid,
                    'author': {'user': {'login': login, 'databaseId': database_id}},
                    'signature': {
                        'isValid': valid,
                        'state': state,
                        'wasSignedByGitHub': by_github,
                        'signer': {'login': signer},
                    },
                }
            }
        }
    })


class CheckDcoTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.repo = self.root / 'repo'
        self.repo.mkdir()
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        subprocess.run(['git', 'init', '-q'], cwd=self.repo, check=True)
        subprocess.run(['git', 'checkout', '-q', '-b', 'main'], cwd=self.repo, check=True)
        self.base = self.commit('Base')

    def commit(self, message, author_name='Dev', author_email='dev@example.com'):
        env = dict(
            os.environ,
            GIT_AUTHOR_NAME=author_name,
            GIT_AUTHOR_EMAIL=author_email,
            GIT_COMMITTER_NAME='Test',
            GIT_COMMITTER_EMAIL='test@example.com',
        )
        subprocess.run(
            ['git', 'commit', '--allow-empty', '-q', '--cleanup=verbatim', '-F', '-'],
            cwd=self.repo, input=message, text=True, env=env, check=True,
        )
        return subprocess.check_output(
            ['git', 'rev-parse', 'HEAD'], cwd=self.repo, text=True
        ).strip()

    def run_check(self, base, head, response='', exit_code=0,
                  repository='binary-companion/calendar-connectors'):
        stub = self.bin / 'gh'
        args_path = self.root / 'gh-args'
        stub.write_text(
            f'#!{sys.executable}\n'
            'import os, sys\n'
            "with open(os.environ['STUB_GH_ARGS'], 'w') as log:\n"
            "    log.write('\\n'.join(sys.argv[1:]))\n"
            "sys.stdout.write(os.environ.get('STUB_GH_OUTPUT', ''))\n"
            "sys.exit(int(os.environ.get('STUB_GH_EXIT', '0')))\n"
        )
        stub.chmod(0o755)
        env = dict(os.environ)
        env['PATH'] = f"{self.bin}{os.pathsep}{env.get('PATH', '')}"
        env['STUB_GH_ARGS'] = str(args_path)
        env['STUB_GH_OUTPUT'] = response
        env['STUB_GH_EXIT'] = str(exit_code)
        if repository is None:
            env.pop('GITHUB_REPOSITORY', None)
        else:
            env['GITHUB_REPOSITORY'] = repository
        result = subprocess.run(
            [sys.executable, str(SCRIPT), base, head],
            cwd=self.repo, env=env, capture_output=True, text=True,
        )
        return result, args_path

    def test_signed_off_commit_passes_without_api(self):
        head = self.commit('Change\n\nSigned-off-by: Dev <dev@example.com>')
        result, args_path = self.run_check(self.base, head)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('DCO satisfied for 1 commit(s).', result.stdout)
        self.assertFalse(args_path.exists())

    def test_signoff_matches_author_email_case_insensitively(self):
        head = self.commit(
            'Change\n\nSigned-off-by: Dev <dev@example.com>',
            author_email='Dev@Example.com',
        )
        result, _ = self.run_check(self.base, head)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_missing_signoff_fails(self):
        head = self.commit('Change')
        result, _ = self.run_check(self.base, head)
        self.assertEqual(result.returncode, 1)
        self.assertIn(
            f'lacks a Signed-off-by trailer matching its author <dev@example.com>',
            result.stdout,
        )

    def test_unsigned_commit_fails_when_another_commit_is_signed(self):
        signed = self.commit('First\n\nSigned-off-by: Dev <dev@example.com>')
        unsigned = self.commit('Second')
        result, _ = self.run_check(self.base, unsigned)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f'Commit {unsigned} lacks a Signed-off-by trailer', result.stdout)
        self.assertNotIn(f'Commit {signed} lacks a Signed-off-by trailer', result.stdout)

    def test_empty_range_passes(self):
        result, _ = self.run_check(self.base, self.base)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('DCO satisfied for 0 commit(s).', result.stdout)

    def test_merge_commit_is_ignored(self):
        subprocess.run(['git', 'checkout', '-q', '-b', 'side'], cwd=self.repo, check=True)
        self.commit('Side\n\nSigned-off-by: Dev <dev@example.com>')
        subprocess.run(['git', 'checkout', '-q', 'main'], cwd=self.repo, check=True)
        self.commit('Main\n\nSigned-off-by: Dev <dev@example.com>')
        env = dict(os.environ, GIT_AUTHOR_NAME='Dev', GIT_AUTHOR_EMAIL='dev@example.com',
                   GIT_COMMITTER_NAME='Test', GIT_COMMITTER_EMAIL='test@example.com')
        subprocess.run(
            ['git', 'merge', '-q', '--no-ff', 'side', '-m', 'Merge side'],
            cwd=self.repo, env=env, check=True,
        )
        head = subprocess.check_output(
            ['git', 'rev-parse', 'HEAD'], cwd=self.repo, text=True
        ).strip()
        result, _ = self.run_check(self.base, head)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('DCO satisfied for 2 commit(s).', result.stdout)

    def test_verified_dependabot_signoff_passes(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        result, args_path = self.run_check(self.base, head, verified_commit(head))
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('DCO satisfied for 1 commit(s).', result.stdout)
        logged = args_path.read_text()
        self.assertIn('owner=binary-companion', logged)
        self.assertIn('name=calendar-connectors', logged)
        self.assertIn(f'oid={head}', logged)

    def test_dependabot_signoff_requires_github_signature(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        for response in (
            verified_commit(head, by_github=False),
            verified_commit(head, valid=False),
            verified_commit(head, state='UNKNOWN_SIGNER'),
            verified_commit(head, signer='octocat'),
        ):
            with self.subTest(response=response):
                result, args_path = self.run_check(self.base, head, response)
                self.assertEqual(result.returncode, 1)
                self.assertIn('GitHub does not verify it', result.stdout)
                self.assertTrue(args_path.exists())

    def test_dependabot_signoff_requires_official_dependabot_author(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        for response in (
            verified_commit(head, login='octocat'),
            verified_commit(head, database_id=1),
        ):
            with self.subTest(response=response):
                result, _ = self.run_check(self.base, head, response)
                self.assertEqual(result.returncode, 1)
                self.assertIn('GitHub does not verify it', result.stdout)

    def test_dependabot_signoff_requires_matching_commit(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        result, _ = self.run_check(self.base, head, verified_commit('0' * 40))
        self.assertEqual(result.returncode, 1)
        self.assertIn('GitHub does not verify it', result.stdout)

    def test_dependabot_signoff_fails_closed_when_api_fails(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        result, _ = self.run_check(self.base, head, response='', exit_code=1)
        self.assertEqual(result.returncode, 1)
        self.assertIn('GitHub API request failed', result.stdout)
        error_response = json.dumps({'errors': [{'message': 'forbidden'}]})
        result, _ = self.run_check(self.base, head, error_response)
        self.assertEqual(result.returncode, 1)
        self.assertIn('GitHub API error: forbidden', result.stdout)

    def test_dependabot_signoff_fails_closed_without_repository(self):
        head = self.commit(
            f'Bump a dependency\n\n{DEPENDABOT_TRAILER}',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        result, args_path = self.run_check(self.base, head, verified_commit(head), repository=None)
        self.assertEqual(result.returncode, 1)
        self.assertIn('GITHUB_REPOSITORY', result.stdout)
        self.assertFalse(args_path.exists())

    def test_other_signoff_trailers_do_not_use_dependabot_alias(self):
        for trailer in (
            'Signed-off-by: Dependabot <support@github.com>',
            'Signed-off-by: dependabot[bot] <other@github.com>',
            'Signed-off-by: dependabot[bot] <support@github.com.example>',
        ):
            with self.subTest(trailer=trailer):
                subprocess.run(['git', 'reset', '-q', '--hard', self.base], cwd=self.repo, check=True)
                head = self.commit(
                    f'Bump a dependency\n\n{trailer}',
                    author_name=DEPENDABOT_AUTHOR,
                    author_email=DEPENDABOT_AUTHOR_EMAIL,
                )
                result, args_path = self.run_check(self.base, head, verified_commit(head))
                self.assertEqual(result.returncode, 1)
                self.assertIn('lacks a Signed-off-by trailer', result.stdout)
                self.assertFalse(args_path.exists())

    def test_dependabot_commit_without_signoff_fails_without_api(self):
        head = self.commit(
            'Bump a dependency',
            author_name=DEPENDABOT_AUTHOR,
            author_email=DEPENDABOT_AUTHOR_EMAIL,
        )
        result, args_path = self.run_check(self.base, head, verified_commit(head))
        self.assertEqual(result.returncode, 1)
        self.assertIn('lacks a Signed-off-by trailer', result.stdout)
        self.assertFalse(args_path.exists())

    def test_workflow_runs_the_script_with_api_token(self):
        workflow = WORKFLOW.read_text()
        self.assertIn('GH_TOKEN: ${{ github.token }}', workflow)
        self.assertIn('python3 scripts/ci/check-dco.py "$BASE_SHA" "$HEAD_SHA"', workflow)


if __name__ == '__main__':
    unittest.main()
