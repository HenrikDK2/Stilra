"""Hand one finished capture to `stilra report --profile`, the one issue-report writer."""

from pathlib import Path
import subprocess
import sys


def publish(directory, env=None):
    """Write the report zip for `directory`; failure to zip must never lose the capture."""
    try:
        result = subprocess.run(
            ["stilra", "report", "--profile", str(directory)],
            env=env,
            capture_output=True,
            text=True,
            timeout=300,
            check=True,
        )
    except (OSError, subprocess.SubprocessError) as error:
        print(f"stilra-profile: zip failed: {error}", file=sys.stderr)
        return None

    lines = result.stdout.splitlines()

    return Path(lines[-1]) if lines else None
