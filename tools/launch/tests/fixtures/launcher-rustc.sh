#!/usr/bin/env bash
# Forward the real compiler, but answer the launcher's sysroot query with a small directory: it
# hashes every library below it, 600 MB of the real toolchain for each new target directory.
set -euo pipefail
if [[ $* == "--print sysroot" ]]; then
  printf '%s\n' "$LAUNCHER_TEST_SYSROOT"
else
  exec "$LAUNCHER_TEST_COMPILER" "$@"
fi
