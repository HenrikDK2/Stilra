"""Show branch status, stat and a scoped or small patch."""

import subprocess
import sys

BASE = "main...HEAD"
PATCH_LIMIT = 400

# Lock files change mechanically: the stat lists them, the patch body skips them.
QUIET_FILES = [":(exclude)Cargo.lock", ":(exclude)flake.lock"]


def git(*args, **kwargs):
    return subprocess.run(["git", "--no-pager", *args], check=True, **kwargs)


def main(paths):
    git("status", "--short")
    git("diff", "--stat", BASE)

    if paths:
        git("diff", BASE, "--", *paths)
        return

    patch = git("diff", BASE, "--", ".", *QUIET_FILES, stdout=subprocess.PIPE).stdout

    if len(patch.splitlines()) > PATCH_LIMIT:
        print(f"Patch exceeds {PATCH_LIMIT} lines. Run just review <paths...>.")
    else:
        sys.stdout.buffer.write(patch)


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except subprocess.CalledProcessError as error:
        sys.exit(error.returncode)
