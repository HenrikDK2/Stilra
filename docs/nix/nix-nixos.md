# NixOS

Import `inputs.stilra.nixosModules.stilra`.

```nix
{
  programs.stilra.enable = true;
  services.displayManager.defaultSession = "stilra";
}
```

- The module installs the Wayland session and enabled components. Portal activation is session-scoped; Files exposes FileManager1 only while running in Stilra.
- Components default enabled; e.g. `programs.stilra.components.screenshot = false` omits screenshots. Match component toggles across NixOS and Home Manager profiles.
- `programs.stilra.installDefaults = true` installs validated `/etc/stilra/config`; the user config wins. Greeter colors come from the system theme.
