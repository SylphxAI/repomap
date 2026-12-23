"""Fast checks for the offline graph scorer. No binary or model needed."""

import unittest

from callers import CLIENTS, LIMIT, fixture, read_edges, score


class TestCallers(unittest.TestCase):
    def test_fixed_universe(self):
        self.assertEqual(set(CLIENTS), {"python", "typescript", "go"})
        for language in CLIENTS:
            files, leaves, callers, gold = fixture(language)
            self.assertEqual((len(callers) * len(leaves), len(gold)), (108, 11))
            self.assertEqual(score(gold, gold, 108)["tn"], 97)
            for file, line, name in [*leaves.values(), *callers]:
                self.assertIn(name + "(", files[file].splitlines()[line - 1])

    def test_empty_predictions_are_misses(self):
        gold = fixture("go")[3]
        empty = score(gold, set(), 108)
        self.assertIsNone(empty["precision"])
        self.assertEqual((empty["fn"], empty["recall"], empty["f1"]), (11, 0, 0))

    def test_wrong_module_counts_twice(self):
        good = ("app.RedPath", "red.Decode")
        wrong = ("app.RedPath", "blue.Decode")
        other = ("app.BluePath", "blue.Decode")
        result = score({good, other}, {wrong, other}, 4)
        self.assertEqual(result["false_positives"], [wrong])
        self.assertEqual(result["false_negatives"], [good])
        self.assertEqual((result["precision"], result["recall"], result["f1"]), (0.5,) * 3)

    def test_validate_sites_before_scoring(self):
        _, leaves, callers, _ = fixture("typescript")
        target = "blue.Flush"
        key = leaves[target]
        source = next(k for k, name in callers.items() if name == "app.Twice")

        def symbol(k):
            return dict(zip(("file", "line", "name"), k))

        site = {"symbol": symbol(source), "at": source[1], "via": "call"}
        data = {"symbol": symbol(key), "deferred_files": 0, "callers": [site, site]}
        self.assertEqual(read_edges(data, target, key, callers), {("app.Twice", target)})
        for change in (
            {"symbol": symbol(leaves["red.Decode"])},
            {"callers": [site] * LIMIT},
            {"callers": [dict(site, via="extends")]},
            {"callers": [dict(site, at=100)]},
            {"callers": [dict(site, symbol=symbol(key))]},
            {"deferred_files": 1},
        ):
            with self.assertRaises(ValueError):
                read_edges(dict(data, **change), target, key, callers)


if __name__ == "__main__":
    unittest.main()
