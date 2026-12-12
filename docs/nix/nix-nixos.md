# NixOS

Import `inputs.stilra.nixosModules.stilra`.

```nix
{
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

- Installs Wayland session/enabled components. Per-session portals; Files exposes FileManager1 only in Stilra.
- Components default on; `programs.stilra.components.screenshot = false` omits screenshots. Match both modules' toggles.
- `programs.stilra.installDefaults = true`: validated `/etc/stilra/config`; user config wins. Greeter colors use system theme.
