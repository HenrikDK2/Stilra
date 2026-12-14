#!/usr/bin/env bash
# Exercise the real launcher without requiring a second Cargo build or network access.
set -euo pipefail
source_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
root=$fixture/repo
mkdir -p "$root/scripts/dev" "$root/tools/dev" "$root/tools/common" "$fixture/bin"
cp "$source_root/scripts/dev/stilra-dev" "$root/scripts/dev/stilra-dev"
touch "$root/Cargo.toml" "$root/Cargo.lock"
export PATH="$fixture/bin:$PATH"
unset CARGO_TARGET_DIR STILRA_DEV_BIN
export BUILD_LOG="$fixture/builds"
cat > "$fixture/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$PWD" >> "$BUILD_LOG"
target=${CARGO_TARGET_DIR:-.target}
mkdir -p "$target/debug"
cat > "$target/debug/stilra-dev" <<'BIN'
#!/usr/bin/env bash
printf 'private: %s\n' "$*"
BIN
chmod +x "$target/debug/stilra-dev"
CARGO
chmod +x "$fixture/bin/cargo"
launcher=$root/scripts/dev/stilra-dev

expect() {
    local label=$1 expected=$2 actual
    shift 2
    actual=$("$@") || { printf '%s: launcher failed\n' "$label" >&2; return 1; }
    if [[ "$actual" != "$expected" ]]; then
        printf '%s: expected %s, got %s\n' "$label" "$expected" "$actual" >&2
        return 1
    fi
}

# A fresh default build and an existing, wrong default binary must not mask a private target.
expect default 'private: check-lines' "$launcher" check-lines
printf '#!/usr/bin/env bash\necho wrong-default\n' > "$root/.target/debug/stilra-dev"
chmod +x "$root/.target/debug/stilra-dev"
expect absolute 'private: check-lines' env CARGO_TARGET_DIR="$fixture/private build" "$launcher" check-lines

# Cargo builds from the root, even when the launcher is invoked from another directory.
cd "$fixture"
expect relative 'private: check-lines' env CARGO_TARGET_DIR='private relative' "$launcher" check-lines
before=$(wc -l < "$BUILD_LOG")
expect reuse 'private: check-lines' env CARGO_TARGET_DIR='private relative' "$launcher" check-lines
[[ $(wc -l < "$BUILD_LOG") == "$before" ]]

# An explicit executable override still wins and never invokes Cargo.
expect override 'wrong-default' env CARGO_TARGET_DIR="$fixture/unused" \
    STILRA_DEV_BIN="$root/.target/debug/stilra-dev" "$launcher" check-lines
[[ $(wc -l < "$BUILD_LOG") == "$before" ]]
