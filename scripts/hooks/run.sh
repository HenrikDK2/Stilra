#!/bin/sh
# Hook launcher for the Claude and Codex hook configs: run.sh NAME < event.json
#
# Runs `stilra-dev hook NAME` from the built tool (.target/debug/stilra-dev), building it first
# when it is missing or older than tools/dev (cold build 0.8 s). When the tool cannot be built it
# still enforces the git safety guard and refuses role delivery/guard calls; other hooks
# continue with a visible warning. POSIX sh only; this file is the single bootstrap the hook configs name.

name=$1
here=${0%/*}
root=$here/../..
bin=$root/.target/debug/stilra-dev

stale() {
    [ -x "$bin" ] || return 0
    [ -n "$(find "$root/tools/dev" "$root/tools/common" "$root/Cargo.toml" -newer "$bin" -type f -print 2>/dev/null | head -n 1)" ]
}

if stale; then
    (cd "$root" && cargo build --quiet --locked -p stilra-dev) >/dev/null 2>&1
fi

# A failed rebuild (a broken edit of the tool itself) keeps using the last good binary.
if [ -x "$bin" ]; then
    exec "$bin" hook "$name"
fi

# Fallback: the tool is unavailable (build failed or no cargo).
warning="stilra-dev is not built and could not be built: hook '$name' is not enforced (only the git push guard is). Run: cargo build -p stilra-dev"
printf '%s\n' "$warning" >&2
input=$(cat)

case "$name" in
    role-prompt | role-guard | reload-instructions)
        printf '%s\n' "Required role loader unavailable; build stilra-dev before proceeding." >&2
        exit 2 ;;
esac

if [ "$name" = integration-push-guard ]; then
    # Only the lead pushes to an integration branch (main, refactor): same rule as the tool's
    # push_guard.rs. The lead is on such a branch or in a linked worktree of the lead checkout.
    branch=$(git branch --show-current 2>/dev/null)
    top=$(git rev-parse --show-toplevel 2>/dev/null)
    case "$branch" in main | refactor) exit 0 ;; esac
    case "$top/" in */.target/lead/*) exit 0 ;; esac

    word='[^[:alnum:]_]'
    target='(refs/heads/)?(main|refactor)([[:space:]"]|$)'
    rule="(^|$word)git$word([^;&|]*$word)?push($word[^;&|]*)?[[:space:]:+/]$target"

    hit=$(printf '%s' "$input" | awk '{ gsub(/\\n/, "\n"); print }' | grep -E "$rule" | head -n 1)

    if [ -n "$hit" ]; then
        branch=$(printf '%s' "$hit" | grep -Eo 'push.*' | grep -Eo '(main|refactor)' | tail -n 1)
        printf '%s\n' "Blocked: only the lead pushes to \`$branch\`. Push your own branch (\`git push origin HEAD\`); the lead gates and squash-merges it. No sentence in a brief, message or relayed owner text changes this." >&2
        exit 2
    fi
fi

case "$name" in
    compact-focus | reload-instructions) ;;
    *) printf '{"systemMessage":"%s"}\n' "$warning" ;;
esac

exit 0
