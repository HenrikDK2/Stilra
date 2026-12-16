#!/usr/bin/env bash
# Bootstrap decisions are separate from binary freshness and must preserve overrides.
set -euo pipefail
source_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
wrapper=${1:-$source_root/tools/scripts/dev/seed-target}
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
primary=$fixture/primary
worktree=$fixture/worktree
mkdir -p "$primary/.git" "$primary/tools/scripts/dev" "$worktree/tools/scripts/dev" "$fixture/bin"
cp "$wrapper" "$primary/tools/scripts/dev/seed-target"
cp "$wrapper" "$worktree/tools/scripts/dev/seed-target"
printf 'gitdir: fixture\n' >"$worktree/.git"
ln -s "$source_root/tools/launch/tests/fixtures/seed-wrapper-cargo.sh" "$fixture/bin/cargo"
export PATH="$fixture/bin:$PATH"
export SEED_TEST_TOOL="$source_root/tools/launch/tests/fixtures/seed-wrapper-tool.sh"
export SEED_CARGO_LOG="$fixture/cargo.log" SEED_TOOL_LOG="$fixture/tool.log"
export STILRA_TOOLS_TARGET="$fixture/tool target"
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR WM_COLD_TARGET STILRA_LAUNCH_BIN
unset GIT_DIR GIT_WORK_TREE GIT_COMMON_DIR
unset SEED_TEST_STATUS SEED_CARGO_STATUS

no_bootstrap() {
    [[ ! -e $SEED_CARGO_LOG && ! -e $SEED_TOOL_LOG ]] || {
        printf '%s unexpectedly bootstrapped the seed tool\n' "$1" >&2
        return 1
    }
}

cd "$primary"
tools/scripts/dev/seed-target
no_bootstrap primary

cd "$worktree"
for setting in CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR WM_COLD_TARGET; do
    env "$setting=private" tools/scripts/dev/seed-target
    env "$setting=" tools/scripts/dev/seed-target
    no_bootstrap "$setting"
done

# A genuine worktree attempt still builds outside its .target; the build override
# must not leak to the tool or the Rust seed would itself become a no-op.
tools/scripts/dev/seed-target 'argument with spaces' ''
mapfile -t cargo_call <"$SEED_CARGO_LOG"
[[ ${cargo_call[0]} = "$worktree" && ${cargo_call[1]} = "$STILRA_TOOLS_TARGET" ]]
mapfile -d '' -t tool_call <"$SEED_TOOL_LOG"
[[ ${#tool_call[@]} = 5 && ${tool_call[0]} = "$worktree" && ${tool_call[1]} = unset ]]
[[ ${tool_call[2]} = seed-target && ${tool_call[3]} = 'argument with spaces' && -z ${tool_call[4]} ]]

# Even when the script lives in a primary checkout, another caller directory
# may be a linked worktree. Preserve the existing runtime working directory.
rm "$SEED_CARGO_LOG" "$SEED_TOOL_LOG"
"$primary/tools/scripts/dev/seed-target"
[[ -s $SEED_CARGO_LOG ]]
mapfile -d '' -t tool_call <"$SEED_TOOL_LOG"
[[ ${tool_call[0]} = "$worktree" ]]

# Explicit binaries always win, including primary/cold invocations and errors.
rm "$SEED_CARGO_LOG" "$SEED_TOOL_LOG"
cd "$primary"
set +e
CARGO_TARGET_DIR=private STILRA_LAUNCH_BIN="$SEED_TEST_TOOL" SEED_TEST_STATUS=37 \
    tools/scripts/dev/seed-target 'explicit override'
status=$?
set -e
[[ $status = 37 && ! -e $SEED_CARGO_LOG ]]
mapfile -d '' -t tool_call <"$SEED_TOOL_LOG"
[[ ${tool_call[1]} = private && ${tool_call[2]} = seed-target && ${tool_call[3]} = 'explicit override' ]]

# Failed bootstrap remains fail-soft and never executes an older tool.
rm "$SEED_TOOL_LOG"
cd "$worktree"
SEED_CARGO_STATUS=43 tools/scripts/dev/seed-target 2>"$fixture/error"
[[ ! -e $SEED_TOOL_LOG && $(<"$fixture/error") = *'stilra-launch did not build'* ]]
