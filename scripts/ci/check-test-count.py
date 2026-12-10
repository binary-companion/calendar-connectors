#!/usr/bin/env python3
"""Fail when a workspace crate falls below its committed Rust test count.

Count the default Cargo inventory (unit, integration and doc tests, including
ignored tests) without executing it. Benchmark entries do not count.
"""

import json
import subprocess
import sys
from pathlib import Path


def main(root):
    def cargo(*args):
        return subprocess.run(['cargo', *args], cwd=root, check=True, text=True,
                              stdout=subprocess.PIPE).stdout

    try:
        floors = json.loads((root / 'scripts/ci/rust-test-floors.json').read_text(encoding='utf-8'))
        if not isinstance(floors, dict) or any(type(n) is not int or n < 0 for n in floors.values()):
            raise ValueError('each test floor must be a non-negative integer')
        metadata = json.loads(cargo('metadata', '--locked', '--no-deps', '--format-version', '1'))
        members = set(metadata['workspace_members'])
        crates = {package['name'] for package in metadata['packages'] if package['id'] in members}
        if crates != floors.keys():
            if missing := crates - floors.keys():
                print('missing floors: ' + ', '.join(sorted(missing)), file=sys.stderr)
            if obsolete := floors.keys() - crates:
                print('obsolete floors: ' + ', '.join(sorted(obsolete)), file=sys.stderr)
            return 1

        failed = False
        for crate in sorted(crates):
            listing = cargo('test', '--locked', '-p', crate, '--', '--list', '--format', 'terse')
            count = sum(line.endswith(': test') for line in listing.splitlines())
            floor = floors[crate]
            print(f'{crate}: {count} tests (floor {floor})')
            if count < floor:
                print(f'{crate} fell below its test floor', file=sys.stderr)
                failed = True
        return int(failed)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f'Cannot check Rust test floors: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main(Path(__file__).resolve().parents[2]))
