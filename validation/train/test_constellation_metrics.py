"""Synthetic retrieval diagnostics; no data or model dependencies."""

import json
import unittest

from constellation_metrics import Stats


CONTROL = [f'private_control_{i}' for i in range(10)]
EXTRA = [f'private_extra_{i}' for i in range(10)]
SWAPPED = CONTROL[:7] + EXTRA[:3]


class TestStats(unittest.TestCase):
    def test_paired_counts_and_project_nets(self):
        s = Stats()
        for repo, gold in [
            ('private_repo_1', {CONTROL[0], EXTRA[0]}),  # multi win
            ('private_repo_1', {CONTROL[-1]}),           # loss: repo ties
            ('private_repo_2', {CONTROL[0], CONTROL[9]}),  # multi loss
            ('private_repo_3', {EXTRA[1]}),             # win
            ('private_repo_3', {EXTRA[2]}),             # win
            ('private_repo_3', {CONTROL[0], CONTROL[5]}),  # both hit
            ('private_repo_3', set(CONTROL + EXTRA)),   # impossible, still scored
        ]:
            s.update(repo, gold, CONTROL, SWAPPED, EXTRA)
        r = s.summary()
        expected = dict(queries=7, multi=4, control_all10=3, candidate_all10=4,
                        control_multi10=2, candidate_multi10=2, control_top1=4, candidate_top1=4,
                        wins=3, losses=2, multi_wins=1, multi_losses=1,
                        projects=3, project_win=1, project_loss=1,
                        multi_projects=3, multi_project_win=1, multi_project_loss=1,
                        rescue_eligible=3, all10_delta_pp=100 / 7, multi10_delta_pp=0,
                        top1_delta_pp=0, top1_ci95_pp=[0, 0])
        self.assertEqual({key: r[key] for key in expected}, expected)
        encoded = json.dumps(r, allow_nan=False)
        self.assertNotIn('private_', encoded)
        self.assertEqual(json.loads(encoded), r)

    def test_oracle_prefix_depth_and_capacity(self):
        s = Stats()
        for gold in [
            {EXTRA[0]},                              # depth 1
            set(CONTROL[5:] + EXTRA[:1]),             # depth 1, needs protected swap
            set(CONTROL[:5] + CONTROL[6:] + EXTRA[2:3]),  # depth 3, ten slots exactly
            set(EXTRA[:5]),                          # depth 5, exceeds actual swap cap
            set(EXTRA),                              # depth 10, needs protected swap
            set(CONTROL + EXTRA[:1]),                # too large even for oracle
            {CONTROL[0]},                            # successful control
            {EXTRA[0], 'unavailable'},               # partial recovery only
        ]:
            s.update('repo', gold, CONTROL, CONTROL, EXTRA)
        r = s.summary()
        self.assertEqual(r['rescue_eligible'], 6)
        self.assertEqual(r['wins'], 0)
        self.assertEqual(r['rescue'], {
            '1': dict(potential=2, retaining_first5=1, requires_protected_swap=1),
            '3': dict(potential=3, retaining_first5=2, requires_protected_swap=1),
            '5': dict(potential=4, retaining_first5=3, requires_protected_swap=1),
            '10': dict(potential=5, retaining_first5=3, requires_protected_swap=2),
        })

    def test_cluster_bootstrap_weights_and_reproducibility(self):
        # Two clusters: one +1 over four queries, one -1 over two. Resampling
        # individual queries or using a fixed denominator gives different tails.
        pairs = [('large', {EXTRA[0], CONTROL[0]})] + [('large', {'other'})] * 3
        pairs += [('small', {CONTROL[0], CONTROL[9]}), ('small', {CONTROL[1]})]
        a, b = Stats(), Stats()
        for s, rows in [(a, pairs), (b, reversed(pairs))]:
            for repo, gold in rows:
                s.update(repo, gold, CONTROL, SWAPPED, EXTRA)
        r = a.summary()
        self.assertEqual(r, a.summary())
        self.assertEqual(r, b.summary())
        self.assertEqual(r['bootstrap']['draws'], 10_000)
        self.assertEqual(r['bootstrap']['unit'], 'repo')
        self.assertEqual(r['all10_ci95_pp'], [-50, 25])
        self.assertEqual(r['multi10_ci95_pp'], [-100, 100])

    def test_empty_short_and_absent_multi(self):
        s = Stats()
        empty = s.summary()
        self.assertEqual(empty['queries'], 0)
        self.assertIsNone(empty['all10_ci95_pp'])
        s.update('a', {'missing'}, [], [], [])
        s.update('b', {'x'}, ['x'], ['x'], [])
        s.update('b', {EXTRA[0]}, CONTROL[:6], CONTROL[:5] + EXTRA[:1], EXTRA[:1])
        r = s.summary()
        self.assertEqual(r['control_top1'], 1)
        self.assertEqual(r['candidate_all10'], 2)
        self.assertEqual(r['multi'], 0)
        self.assertIsNone(r['multi10_delta_pp'])
        self.assertIsNone(r['multi10_ci95_pp'])
        self.assertEqual(empty['rescue']['1']['potential'], 0)
        self.assertEqual(r['rescue']['1']['potential'], 1)

    def test_invalid_inputs_do_not_change_counts(self):
        s = Stats()
        empty = s.summary()
        valid = dict(repo='repo', gold={'x'}, control=CONTROL, candidate=SWAPPED, challengers=EXTRA)
        for override in [
            dict(gold=set()), dict(gold={1}), dict(repo=None),
            dict(control=CONTROL + ['x'], candidate=CONTROL + ['x']),
            dict(control=CONTROL[:-1] + CONTROL[:1]), dict(candidate=CONTROL[:-1]),
            dict(candidate=CONTROL[:-1] + CONTROL[:1]), dict(candidate=CONTROL[:-1] + ['x']),
            dict(candidate=EXTRA[:1] + CONTROL[1:]), dict(candidate=CONTROL[:6] + EXTRA[:4]),
            dict(candidate=CONTROL, challengers=CONTROL[:1]), dict(challengers=EXTRA + ['x']),
            dict(challengers=EXTRA[:3] + EXTRA[:1]),
        ]:
            with self.subTest(override=override), self.assertRaises(ValueError):
                s.update(**(valid | override))
        self.assertEqual(s.summary(), empty)
