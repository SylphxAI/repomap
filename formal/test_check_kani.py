"""Regression tests for the Gate 2 Kani evidence checker."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SUCCESS = 'VERIFICATION:- SUCCESSFUL'
SUMMARY = 'Complete - 3 successfully verified harnesses, 0 failures, 3 total.'
BUDGET = '''Checking harness exact_map_budget...
Check 3: exact_map_budget.assertion.3
    - Status: SUCCESS
    - Description: "assertion failed: budget::fits(chars, note, tokens) ==
capacity >= chars as u128 && capacity - chars as u128 >= note as u128"'''
FIXTURE = '''Checking harness fixture_directory_boundary...
Check 9: fixture_directory_boundary.assertion.1
    - Status: SUCCESS
    - Description: "assertion failed: containment::under(file, dir) == expected"'''
STEM = '''Checking harness resolver_stem_utf8...
Check 64: resolver_stem_utf8.assertion.1
    - Status: SUCCESS
    - Description: "assertion failed: stem::strip_ext(file) == &file[..end]"'''
REPORT = [BUDGET, SUCCESS, FIXTURE, SUCCESS, STEM, SUCCESS, SUMMARY]


class KaniEvidenceTests(unittest.TestCase):
    def check_report(self, rows):
        with tempfile.TemporaryDirectory() as directory:
            log = Path(directory) / 'kani.log'
            log.write_text('\n'.join(rows) + '\n')
            return subprocess.run(
                [sys.executable, Path(__file__).with_name('check_kani.py'), log],
                capture_output=True, text=True, check=False,
            )

    def test_complete_report(self):
        result = self.check_report(REPORT)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_required_claim_in_each_harness(self):
        for index in (0, 2, 4):
            block = REPORT[index]
            for replacement in (
                block.splitlines()[0],
                block.replace('SUCCESS', 'FAILURE'),
                block.replace('SUCCESS', 'UNREACHABLE'),
                block.replace('assertion failed:', 'attempt to add with overflow:'),
                block.replace('.assertion.', '_other.assertion.'),
            ):
                with self.subTest(index=index, replacement=replacement):
                    rows = REPORT.copy()
                    rows[index] = replacement
                    self.assertEqual(self.check_report(rows).returncode, 1)

    def test_rejects_inconsistent_evidence(self):
        # Change only one kind of evidence at a time; the other two still pass.
        cases = {
            'duplicate masks missing harness': [REPORT[2], *REPORT[1:]],
            'unknown replacement harness': ['Checking harness other...', *REPORT[1:]],
            'orphan success before first harness': [SUCCESS, REPORT[0], *REPORT[2:]],
            'duplicate success masks missing result': [*REPORT[:2], SUCCESS, REPORT[2], *REPORT[4:]],
            'completion before last success': [*REPORT[:-2], SUMMARY, SUCCESS],
            'missing result': REPORT[:1] + REPORT[2:],
            'failed result': [REPORT[0], 'VERIFICATION:- FAILED', *REPORT[2:]],
            'extra success': [*REPORT[:-1], SUCCESS, SUMMARY],
            'truncated before completion': REPORT[:-1],
            'duplicate completion': [*REPORT, SUMMARY],
            'contradictory completion': [
                *REPORT[:-1], 'Complete - 2 successfully verified harnesses, 1 failure, 3 total.',
            ],
        }
        for name, rows in cases.items():
            with self.subTest(name=name):
                result = self.check_report(rows)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertNotIn('Traceback', result.stderr)


if __name__ == '__main__':
    unittest.main()
