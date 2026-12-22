"""Regression tests for the Gate 2 Kani evidence checker."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SUCCESS = 'VERIFICATION:- SUCCESSFUL'
SUMMARY = 'Complete - 3 successfully verified harnesses, 0 failures, 3 total.'
REPORT = [
    'Checking harness exact_map_budget...', SUCCESS,
    'Checking harness fixture_directory_boundary...', SUCCESS,
    'Checking harness resolver_stem_utf8...', SUCCESS,
    SUMMARY,
]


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
