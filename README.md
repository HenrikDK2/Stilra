# wm

This desktop-environment project starts with a minimal Rust window manager.
The current binary prints its version and exits. Smithay is under consideration
for the Wayland backend.

## Quickstart

On x86_64 Linux with Nix flakes enabled, run:

```sh
nix develop -c just check
```

For interactive development, enter the shell with `nix develop`.
Use `just build-dev` and run `./target/debug/wm` to see the stub's version.
Use `nix build` to produce the release executable at `result/bin/wm`.
Nested runs, isolated graphical sessions and benchmarks are still pending.

The window manager lives in [packages/wm/compositor](packages/wm/compositor/); [docs/architecture.md](docs/architecture.md) maps the repository.
See [docs](docs/) for project research and [AGENTS.md](AGENTS.md) for workspace instructions.
