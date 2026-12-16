import unittest

import opt_verify


class Bisect(unittest.TestCase):
    def test_finds_single_culprit_in_log_n_runs(self):
        names = [f"s{i}" for i in range(16)]
        runs = []

        def fails(subset):
            runs.append(subset)
            return "s11" in subset

        self.assertEqual(opt_verify.bisect(fails, names), ["s11"])
        self.assertLessEqual(len(runs), 8)

    def test_interaction_returns_the_pair_set(self):
        def fails(subset):
            return "a" in subset and "d" in subset

        self.assertEqual(
            opt_verify.bisect(fails, ["a", "b", "c", "d"]), ["a", "b", "c", "d"]
        )


if __name__ == "__main__":
    unittest.main()
