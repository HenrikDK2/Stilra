# NixOS

Import `inputs.stilra.nixosModules.stilra`.

```nix
{
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

- Installs Wayland session/enabled components. Portal activation session-scoped; Files exposes FileManager1 only in Stilra.
- Components enabled by default; `programs.stilra.components.screenshot = false` omits screenshots. Match NixOS/Home Manager toggles.
- `programs.stilra.installDefaults = true`: validated `/etc/stilra/config`; user config wins. Greeter colors use system theme.
