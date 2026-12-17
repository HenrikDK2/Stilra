# Prebuilt tools

Session cost of a tool is cold compile × P(built) + calls × latency ([iteration speed](../agents/workflows/iteration-speed.md)). Two levers cut the compile term.

## stilra-hot

[tools/hot](../../tools/hot) holds the hot path: agent hooks, `ctx`, `read`, `section`, `layout` and `q`. It depends only on `stilra-tool-common`, so its sources rarely change and its cold build is short. `stilra-dev` keeps every other command; `layout --tests` still runs there as `layout-tests`.

## Resolution order

`tools/scripts/dev/lib/tool-run` serves both wrappers (`stilra-hot`, `stilra-dev`):

1. A built binary runs at once. When a source is newer, one background job refreshes it (download first, then launcher build); the call never waits.
2. No binary: `lib/tool-fetch` downloads the build for the current source key.
3. No download: the launcher builds it, blocking.

## Publishing

`lib/tool-key` hashes the git tree of the tool, `tools/common`, `libs/platform/file-uri` (dev), toolchain and cargo config. It declines when those paths have uncommitted edits, so a local build wins. [publish-tools](../../.github/workflows/publish-tools.yml) builds the missing keys on dev and staging pushes and publishes the public release `tools-<key>` with the binary and its sha256, using `GITHUB_TOKEN` only; the newest 40 releases stay. No secret is read or logged by the fetch.

The fetch checks the sha256 and that the binary prints usage, else discards it. Linux x86_64 only. Bump the key's leading number in `tool-key` when the build recipe (profile, flags) changes without a source change.

`STILRA_TOOLS_URL` overrides the download base (tests).
