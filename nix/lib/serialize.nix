{ lib }:
let
  inherit (lib) concatMapStrings concatStringsSep mapAttrsToList;
  line = value:
    if lib.hasInfix "\n" value || lib.hasInfix "\r" value then
      throw "Stilra values and headers must fit on one line"
    else value;
  quote = value: ''"${builtins.replaceStrings [ "\\" "\"" ] [ "\\\\" "\\\"" ] (line value)}"'';
  # A connector as it is, make, model and serial in quotes.
  monitor = name: if lib.hasInfix " " name then quote name else line name;
  special = value: builtins.isAttrs value && (value ? _quote || value ? _words);
  boolean = parent: name: value:
    let
      onOff = (parent == "" && builtins.elem name [ "panel" "notifications" "wallpaper" "animations" "allow-tearing" "bell-flash" ])
        || name == "vrr"
        || (parent == "screenshare" && name == "keepalive")
        || (parent == "idle" && builtins.elem name [ "dim" "lock" "screen-off" "suspend" ]);
    in if onOff then (if value then "on" else "off") else (if value then "yes" else "no");
  scalar = parent: name: value:
    if builtins.isBool value then boolean parent name value
    else if value == null then "none"
    else if builtins.isFloat value then builtins.toJSON value
    else if builtins.isPath value then line "${value}"
    else if builtins.isAttrs value && value ? _quote then quote value._quote
    else if builtins.isAttrs value && value ? _words then concatStringsSep " " (map (arg: quote (toString arg)) value._words)
    else if parent == "panel" && builtins.elem name [ "tray-hidden" "tray-order" ] && builtins.isList value then
      quote (concatStringsSep " " (map toString value))
    else if parent == "panel" && name == "outputs" then
      concatStringsSep " " (map monitor (lib.toList value))
    else if parent == "panel" && name == "dock" && value == [] then quote ""
    else if lib.hasPrefix "action " parent && name == "command" && builtins.isList value then
      concatStringsSep " " (map (arg: quote (toString arg)) value)
    else if parent == "menu" && builtins.isList value then
      (if value == [] then "none" else line (concatStringsSep " " (map toString value)))
    else if builtins.isList value then
      concatStringsSep (if builtins.elem name [ "columns" "dock" "hide" "workspaces" ] then " " else ", ")
        (map (scalar parent name) value)
    else line (toString value);
  body = indent: parent: attrs:
    concatStringsSep "" (mapAttrsToList (name: value: entry indent parent name value)
      (removeAttrs attrs [ "_entries" ]))
    + concatMapStrings ({ name, value }: entry indent parent name value) (attrs._entries or []);
  entry = indent: parent: name: value:
    if value == null && parent != "keybinds" && parent != "keys" then ""
    else if builtins.isList value && value != [] && lib.all (item: builtins.isAttrs item && !special item) value then
      concatMapStrings (entry indent parent name) value
    else if builtins.isAttrs value && !special value then
      "${indent}${line name} {\n${body (indent + "    ") name value}${indent}}\n"
    else "${indent}${line name} = ${scalar parent name value}\n";
in
settings:
let
  blocks = kind: lib.mapAttrs' (name: value: lib.nameValuePair "${kind} ${monitor name}" value)
    (settings."${kind}s" or {});
  named = blocks "output" // blocks "wallpaper";
in
if builtins.intersectAttrs settings named != {} then
  throw "Define each Stilra output and wallpaper once, in outputs or wallpapers or as a named block"
else body "" "" (removeAttrs settings [ "outputs" "wallpapers" ] // named)
