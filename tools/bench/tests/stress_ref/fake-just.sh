#!/usr/bin/env bash
# Stand in for the selected revision's expensive build and desktop recipe.
set -euo pipefail
[[ ${1-} == bench-stress ]]
[[ $CARGO_TARGET_DIR == .target && $STILRA_BENCH_PROFILE == release ]]
[[ $(umask) == 0077 ]]
fixture=$STRESS_REF_FIXTURE
mkdir -p "$fixture/calls"
count=0
[[ ! -f $fixture/calls/count ]] || read -r count < "$fixture/calls/count"
count=$((count + 1))
printf '%s\n' "$count" > "$fixture/calls/count"
printf -v call '%s/calls/%03d' "$fixture" "$count"
mkdir -p "$call"
printf '%s\0' "$@" > "$call/argv"
printf '%s\n' "$PWD" > "$call/cwd"
umask > "$call/umask"
revision=$(git rev-parse HEAD)
printf '%s\n' "$revision" > "$call/revision"
git worktree list --porcelain > "$call/worktrees"
cat source.txt > "$call/source"
git diff --exit-code
git diff --cached --exit-code
if git symbolic-ref -q HEAD; then
    printf 'fixture expected a detached worktree\n' >&2
    exit 90
fi
if [[ $count == 1 && -n $STRESS_REF_MOVE_ORIGIN ]]; then
    git --git-dir="$STRESS_REF_ORIGIN" update-ref refs/heads/topic/stress "$STRESS_REF_ADVANCE_TO"
fi
printf 'run %s stdout revision=%s\n' "$count" "$revision"
printf 'run %s stderr\n' "$count" >&2
if [[ $STRESS_REF_FAIL_BUILD == "$count" ]]; then
    printf 'build failed before producing captures\n' >&2
    exit 43
fi
if [[ -f .target/release/fixture-artifact ]]; then
    cat .target/release/fixture-artifact > "$call/reused-artifact"
fi
mkdir -p .target/release
printf '%s\n' "$revision" > .target/release/fixture-artifact
if [[ -n ${STRESS_REF_CARGO_CASE:-} ]]; then
    export STRESS_BUILD_VALUE=initial RUSTFLAGS=
    flags=()
    [[ -f .target/build-input ]] || printf initial > .target/build-input
    if (( count > 1 )); then
        case "$STRESS_REF_CARGO_CASE" in
            environment) export STRESS_BUILD_VALUE=changed ;;
            flags) export RUSTFLAGS='--cfg stress_fixture_flag' ;;
            features) flags+=(--features extra) ;;
            build-input) printf changed > .target/build-input ;;
            missing) rm .target/release/stress-fixture ;;
            corrupt) printf corrupted > .target/release/stress-fixture ;;
        esac
    fi
    cargo build --quiet --locked --release --message-format=json "${flags[@]}" > "$call/cargo.jsonl"
    .target/release/stress-fixture > "$call/cargo-output"
fi
last=${!#}
before_last=$(($# - 1))
[[ ${!before_last} == --out && $last == .target/stress/run-* ]]
out=$last
mkdir -p "$out/profile/.hidden" .target/logs
printf 'capture for run %s\n' "$count" > "$out/profile/report.md"
printf '{"revision":"%s","run":%s}\n' "$revision" "$count" > "$out/profile/report.json"
printf 'trace for run %s\n' "$count" > "$out/profile/trace.json"
printf 'hidden evidence %s\n' "$count" > "$out/profile/.hidden/samples"
ln -s "$fixture/outside-secret.txt" "$out/profile/external-link"
{
    printf 'harness-first-%s\n' "$count"
    for ((row = 1; row <= 400; row++)); do
        printf 'run-%s log-%s\n' "$count" "$row"
    done
    printf 'harness-last-%s\n' "$count"
} > .target/logs/bench-stress.log
printf 'diagnostic for run %s\n' "$count" > .target/logs/wm.log
if [[ $STRESS_REF_FAIL_RUN == "$count" ]]; then
    printf 'failed run %s diagnostics\n' "$count" > "$out/failure.txt"
    printf 'stress workload failed in run %s\n' "$count" >&2
    exit 23
fi
if [[ $count == 1 ]]; then
    case "$STRESS_REF_MUTATE" in
        source) printf 'modified source\n' > source.txt ;;
        revision) git reset --hard "$STRESS_REF_ADVANCE_TO" ;;
    esac
fi
