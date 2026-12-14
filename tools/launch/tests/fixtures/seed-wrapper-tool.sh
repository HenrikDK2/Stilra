#!/usr/bin/env bash
set -euo pipefail
printf '%s\0' "$PWD" "${CARGO_TARGET_DIR-unset}" "$@" >>"$SEED_TOOL_LOG"
exit "${SEED_TEST_STATUS:-0}"
