# Prebuilt tools

How `stilra-dev` is downloaded prebuilt instead of compiled. Prebuilt binaries cut the compile part of a tool's [session cost](stress-loop.md#iteration-speed). Fast agent read/run helpers live in [developer tools](devtools.md).

## Resolution order

`tools/scripts/dev/lib/tool-run` serves `stilra-dev`:

1. A built binary runs at once. When a source is newer, one background job refreshes it (download first, then launcher build). A lock keeps it to one job and ends with it; `stilra-dev.refreshed` records its start. A command that gives a verdict (`tool_judges`: `lint`, `gate`, `check-*`, `test-crates` and others) waits for the refresh and fails with it, because an older binary may not know a new rule.
2. No binary: `lib/tool-fetch` fetches the build for the current source key from Cachix.
3. No download: the launcher builds it, blocking.

## Publishing

`lib/tool-key` hashes the git tree of the tool, `tools/common`, `libs/platform/file-uri` (dev), toolchain and cargo config. It declines when those paths have uncommitted edits, so a local build wins. Bump the key's leading number there when the build recipe (profile, flags) changes without a source change.

On `dev` and `staging` pushes, [publish-tools](../../.github/workflows/publish-tools.yml) builds the missing keys. With `CACHIX_AUTH_TOKEN` it adds each binary to the nix store, pushes it to the public Cachix cache `stilra` (xz) and pins it as `tools-<tool>-<key>`. The newest 40 pins per tool stay. There are no GitHub releases or tags.

## Fetching

The fetch needs no token and no nix. It reads the public pin list (`app.cachix.org/api/v1/cache/stilra/pin`) for the store path and the narinfo for the NAR, then unpacks the one-file NAR (128-byte header, then the contents). It checks the NAR size and hash (hash only when nix exists) and that the binary prints usage; otherwise it discards it. Linux x86_64 only.

`STILRA_CACHIX_API` and `STILRA_CACHIX_URL` override the pin API and cache base (tests).
