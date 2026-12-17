#!/usr/bin/env bash
# Fixtures for dev-guard (unknown -p, zero-test hint) and wait-for (background completion).
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
guard=$root/tools/scripts/dev/dev-guard
waiter=("${STILRA_DEV_BIN:-$root/tools/scripts/dev/stilra-dev}" wait-for)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/ws/alpha/src" "$work/ws/beta/src"
printf '[workspace]\nmembers = ["alpha", "beta"]\nresolver = "3"\n' >"$work/ws/Cargo.toml"
for crate in alpha beta; do
  printf '[package]\nname = "stilra-%s"\nversion = "0.1.0"\nedition = "2024"\n' "$crate" >"$work/ws/$crate/Cargo.toml"
  : >"$work/ws/$crate/src/lib.rs"
done
(cd "$work/ws" && cargo generate-lockfile --offline >/dev/null 2>&1)
export STILRA_GUARD_MANIFEST=$work/ws/Cargo.toml

"$guard" packages build -p stilra-alpha --package=stilra-beta -pstilra-alpha -- -p nonsense
"$guard" packages test --workspace
"$guard" packages build -p 'stilra-*'

status=0
"$guard" packages build -p stilra-alpa 2>"$work/err" || status=$?
[[ $status -eq 2 ]] || { echo "unknown package must exit 2, got $status"; exit 1; }
grep -q 'unknown package stilra-alpa; did you mean stilra-alpha' "$work/err" || { cat "$work/err"; exit 1; }

printf 'Starting 0 tests across 1 binary\n' >"$work/none.log"
"$guard" zero-tests "$work/none.log" 2>"$work/hint"
grep -q 'composed::tests' "$work/hint" || { echo "missing :: hint"; exit 1; }
printf 'Starting 3 tests across 1 binary\n' >"$work/some.log"
[[ -z $("$guard" zero-tests "$work/some.log" 2>&1) ]] || { echo "hint printed for a run with tests"; exit 1; }

# wait-for: a background job finishes later; an existing file with no pattern returns at once.
( sleep 0.5; echo 'step one' >"$work/job.log"; sleep 0.3; echo 'job finished' >>"$work/job.log" ) &
"${waiter[@]}" "$work/job.log" 'job finished' 20 >/dev/null
grep -q 'job finished' "$work/job.log"
wait
"${waiter[@]}" "$work/job.log" >/dev/null
status=0
"${waiter[@]}" "$work/missing" '' 1 2>"$work/err" || status=$?
[[ $status -eq 124 ]] || { echo "timeout must exit 124, got $status"; exit 1; }
status=0
"${waiter[@]}" "$work/job.log" 'never appears' 1 2>/dev/null || status=$?
[[ $status -eq 124 ]] || { echo "unmatched pattern must exit 124, got $status"; exit 1; }
echo "dev guard fixtures: passed"
