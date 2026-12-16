import unittest

from stress_command import CACHED_SCRIPT, DEVENV, inner_command

WORKLOAD = ["--windows", "1"]
TAIL = ["just", "bench-stress", *WORKLOAD, "--out", ".target/stress/run-002"]
ENV = ["env", "CARGO_TARGET_DIR=.target", "STILRA_BENCH_PROFILE=release"]
FILE = f"{DEVENV}/{'ab12' * 8}.sh"


def cached(file=FILE, script=CACHED_SCRIPT, tail=TAIL):
    return ["bash", "-c", script, "bench-stress-ref", file, *ENV, *tail]


class CommandTest(unittest.TestCase):
    def check(self, command):
        return inner_command(command, WORKLOAD, 2)

    def test_old_form(self):
        self.check(["nix", "develop", ".", "--command", "bash", *ENV, *TAIL])

    def test_cached_form(self):
        self.assertEqual(self.check(cached())[-len(TAIL) :], TAIL)

    def test_rejects(self):
        for bad in (
            cached(script='source "$1"; shift; exec "$@"'),
            cached(file=f"{DEVENV}/../{'ab12' * 8}.sh"),
            cached(file=f"{DEVENV}/sub/{'ab12' * 8}.sh"),
            cached(file=f"{DEVENV}/ABCD.sh"),
            cached(file="/tmp/" + "ab12" * 8 + ".sh"),
            cached(tail=TAIL[:-1] + [".target/stress/run-009"]),
            ["bash", "-c", "exec", "x"],
        ):
            with self.assertRaises(AssertionError, msg=bad):
                self.check(bad)


if __name__ == "__main__":
    unittest.main()
