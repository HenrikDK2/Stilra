#!/usr/bin/env python3
"""False positives the Bash guards fixed (allowed) and true positives they keep (refused).

python3 scripts/hooks/test-guard-advice.py   (also run by test-hooks.py)
Every refusal text must name the working alternative.
"""

import json
import pathlib
import subprocess
import sys
import unittest

HOOKS = pathlib.Path(__file__).resolve().parent
GUARDS = ["no-heredoc-patch.py", "token-guard.py"]
NESTED = (
    "git commit -m \"$(cat <<'EOF'\nfix: write_text\n\npython3 - <<'X'\n"
    "open(p, 'w')\nX\nEOF\n)\" -- f"
)


def run(command: str) -> tuple[int, str]:
    event = json.dumps({"tool_input": {"command": command}, "cwd": str(HOOKS)})

    for guard in GUARDS:
        done = subprocess.run(
            [sys.executable, str(HOOKS / guard)], input=event, text=True, capture_output=True
        )

        if done.returncode:
            return done.returncode, done.stderr

    return 0, ""


class GuardAdvice(unittest.TestCase):
    def allowed(self, command):
        code, error = run(command)
        self.assertEqual(code, 0, f"{command!r} was refused: {error}")

    def refused(self, command, expect):
        code, error = run(command)
        self.assertEqual(code, 2, f"{command!r} was allowed")
        self.assertIn(expect, error)

    def test_heredoc_text_that_only_mentions_writes_is_allowed(self):
        self.allowed("python3 -I - <<'EOF'\nprint(\"open(p, 'w') writes\")\nEOF")
        self.allowed(NESTED)
        self.allowed(
            "cat > /s/scratchpad/p.py <<'EOF'\nx = \"python3 - <<'T'\\nopen(a, 'w')\\nT\"\nEOF"
        )

    def test_heredoc_that_really_writes_is_refused_with_the_tool(self):
        self.refused("python3 - <<'EOF'\nopen('a.txt', 'w').write('x')\nEOF", "Edit/Write")
        self.refused("python3 - <<'EOF'\nPath('a').write_text('x')\nEOF", "scratchpad")

    def test_poll_refusals_name_the_wait(self):
        self.refused("while kill -0 123; do sleep 1; done", "tail --pid=PID")
        self.refused("sleep 30; cat x", "run_in_background")
        self.allowed("sleep 2; cat AGENTS.md")

    def test_backticks_in_double_quoted_event_text_are_refused_with_single_quotes(self):
        self.refused('scripts/dev/lead-event "saw `foo` fail"', "single quotes")
        self.refused('scripts/dev/lead-event "x $(date)"', "single quotes")
        self.allowed("scripts/dev/lead-event 'saw `foo` fail'")
        self.allowed('scripts/dev/lead-event "plain text"')


if __name__ == "__main__":
    unittest.main()
