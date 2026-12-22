{
  allow-tearing = true;
  animations = { enabled = true; open = "ease-out 160ms"; };
  files = {
    view = "grid";
    compress-level.zip = 6;
    devices = { hide = [ "/boot" "/efi" ]; show-unmounted = true; };
    "action open-code" = { label = "Open in Code"; command = [ "code" "--goto" "%f" ]; };
    editor = "code.desktop";
    keys."Ctrl+D" = null;
    menu = { file = [ "open" "edit" "open-code" "properties" ]; background = [ "new-folder" "paste" ]; };
  };
  focus-follows-mouse = false;
  focus-indicator = "context";
  focus-indicator-style = "handle";
  gaps = { inner = 8; outer = 12; };
  gestures.swipe-3-left = "layout next";
  idle = { dim = "4m"; lock = "5m"; suspend = false; };
  image-viewer.transition = "fade";
  # Omit to use XKB_DEFAULT_LAYOUT (set from services.xserver.xkb.layout on NixOS).
  keyboard-layouts = [ "dk" "us" ];
  keybinds = { "Super+D" = null; "Super+Return" = "terminal"; };
  output = { reference-white = 203; scale = 1.25; workspaces = "numbered"; };
  outputs = {
    "DP-1" = { position = [ 0 0 ]; vrr = "auto"; };
    "HDMI-A-1" = { enabled = false; };
    "Example U2720Q 8B7Q2H3" = { primary = true; workspaces = [ 1 4 7 ]; };
  };
  panel = {
    dock = [ "Alacritty" "firefox" "files" ];
    enabled = true;
    outputs = [ "DP-1" "Example U2720Q 8B7Q2H3" ];
    tray-hidden = [ "chat" "sync" ];
    tray-order = [ "network" "chat" "sync" ];
  };
  screenshare = {
    border = true;
    "exclude password-managers" = {};
    exclude = [
      { app-id = "org.keepassxc.*"; mode = "blur"; }
      { title._quote = "*# draft*"; }
    ];
  };
  task-manager.initial-view = "all";
  terminal._words = [ "alacritty" "--title" ''Work "files"\docs'' ];
  theme.accent = "#f5a524";
  wallpaper = { color = "#1e1e2e"; mode = "solid"; transition = "none"; };
  wallpapers."DP-1".color = "#205080";
  window.opacity = "100%";
  _entries = [
    { name = "animations"; value = true; }
    { name = "layout three-columns"; value.columns = [ 1 1 1 ]; }
    { name = "layout centered"; value = {
        columns = [ "25%" "50%" "25%" ];
        fill = [ "middle" "left" "right" ];
        gaps.inner = 4;
      };
    }
    { name = "layout stack"; value.columns = [ 1 ]; }
    { name = "app thunderbird"; value = {
        start._words = [ "thunderbird" ];
        silent = true;
        tile-slot = 1;
        workspace = 3;
      };
    }
    { name = "app discord"; value = {
        global-keys = [ "F13" "Ctrl+Shift+M" ];
        silent = true;
        start._words = [ "discord" ];
        tile-slot = 2;
        workspace = 3;
      };
    }
    { name = "app steam"; value = {
        start._words = [ "steam" ];
        silent = true;
        tile-slot = 3;
        workspace = 3;
      };
    }
    { name = "input *touchpad*"; value = { tap = true; natural-scroll = false; }; }
  ];
}
