# NixOS module: register wm-portal with the stock xdg-desktop-portal frontend.
# Pass this flake's package as `wm`, for example through specialArgs:
#   specialArgs.wm = inputs.wm.packages.x86_64-linux.wm;
# The package installs wm.portal, wm-portals.conf and the D-Bus service file.
{ wm, ... }:
{
  xdg.portal = {
    enable = true;
    extraPortals = [ wm ];
    config.wm = {
      default = [ "kde" "gtk" ];
      "org.freedesktop.impl.portal.ScreenCast" = [ "wm" ];
      "org.freedesktop.impl.portal.Screenshot" = [ "wm" ];
      "org.freedesktop.impl.portal.Access" = [ "wm" ];
      "org.freedesktop.impl.portal.GlobalShortcuts" = [ "wm" ];
      "org.freedesktop.impl.portal.Inhibit" = [ "wm" ];
    };
  };
}
