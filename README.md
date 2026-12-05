# Stilra

Stilra is a Wayland desktop environment written in Rust: a compositor (`wm`), a panel, a
wallpaper client, a screen-sharing portal and shared libraries, all on `wayland-*` crates only.

## Quickstart

On x86_64 Linux with Nix flakes enabled, run:

```sh
nix develop -c just check
```

For interactive development, enter the shell with `nix develop`.
Build output goes to `.target/`; `just build-dev` builds a development `wm` at `.target/debug/wm`.
Use `nix build .#wm`, `.#panel` or `.#desktop` for installable packages under `result/`.

## Layout

- `packages/<package>/<crate>/`: components, folder name = crate name (`packages/wm/wm` builds binary `wm`).
- `libs/<part>/`: shared library crates, named `stilra-<part>`.
- `docs/`: [docs/architecture.md](docs/architecture.md) maps the repository.
- `scripts/`: entry points behind the `.justfile` recipes.
- `nix/`: Rust toolchain pin read by `flake.nix`.

See [AGENTS.md](AGENTS.md) for workspace instructions.
