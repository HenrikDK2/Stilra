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

## Configure with Nix

Import `homeManagerModules.stilra` and set `programs.stilra.enable = true` to
manage your desktop settings in Nix. Import `nixosModules.stilra` to add the
Wayland session and portal on NixOS. See [Configure Stilra with Nix](docs/nix.md)
for a full example and the nixpkgs license policy.

## Try it

Run the whole desktop (compositor, panel, wallpaper, portal) in a window on your
current Wayland session:

```sh
nix develop -c just desktop    # or, without a checkout: nix run .#nested
```

Click into the window to capture keyboard and pointer: Super and every other shortcut
then go to Stilra. Right Ctrl releases them (`nested-host-key` in
`~/.config/stilra/config`). Options: `--size WxH` (default 80% of your screen),
`--config FILE`, `--private-bus` (own D-Bus session instead of yours).

## Layout

- `packages/<role>/<component>/<crate>/`: components, folder name = crate name (`packages/compositor/wm/wm` builds binary `wm`).
- `libs/<layer>/<part>/`: shared library crates, named `stilra-<part>`.
- `docs/`: [docs/architecture.md](docs/architecture.md) maps the repository.
- `scripts/`: entry points behind the `.justfile` recipes, grouped in `flows/`, `bench/`, `checks/`, `hooks/`, `dev/`, `lib/`.
- `nix/`: Rust toolchain pin read by `flake.nix`.

See [AGENTS.md](AGENTS.md) for workspace instructions.
