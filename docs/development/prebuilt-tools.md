# Prebuilt tools

Session cost of a tool is cold compile × P(built) + calls × latency ([iteration speed](stress-loop.md#iteration-speed)). Prebuilt binaries cut the compile term; fast agent read/run helpers live in [developer tools](devtools.md).

## Resolution order

`tools/scripts/dev/lib/tool-run` serves `stilra-dev`:

1. A built binary runs at once. When a source is newer, one background job refreshes it (download first, then launcher build). A lock keeps it to one job and ends with it; `stilra-dev.refreshed` records its start. A command that gives a verdict (`tool_judges`: `lint`, `gate`, `check-*`, `test-crates` and others) waits for the refresh and fails with it, because an older binary may not know a new rule.
2. No binary: `lib/tool-fetch` fetches the build for the current source key from Cachix.
3. No download: the launcher builds it, blocking.

## Publishing

`lib/tool-key` hashes the git tree of the tool, `tools/common`, `libs/platform/file-uri` (dev), toolchain and cargo config. It declines when those paths have uncommitted edits, so a local build wins. [publish-tools](../../.github/workflows/publish-tools.yml) builds the missing keys on dev and staging pushes, adds the binary to the nix store, pushes it to the public Cachix cache `stilra` (xz) and pins it as `tools-<tool>-<key>` with `CACHIX_AUTH_TOKEN`. The newest 40 pins per tool stay. There are no GitHub releases or tags.

The fetch needs no token and no nix: it reads the public pin list (`app.cachix.org/api/v1/cache/stilra/pin`) for the store path, the narinfo for the NAR, and unpacks the one-file NAR (header 128 bytes, then the contents). It checks the NAR size and hash (hash only when nix exists) and that the binary prints usage, else discards it. Linux x86_64 only. Bump the key's leading number in `tool-key` when the build recipe (profile, flags) changes without a source change.

`STILRA_CACHIX_API` and `STILRA_CACHIX_URL` override the pin API and cache base (tests).
