{ lib, root ? ../../. }:
let
  # Registry procedural macros can read arbitrary caller resources. The audited
  # Cargo.lock and reader hashes must match or evaluation fails loudly.
  audited = import ./audited.nix { inherit root; };
  workspace = (builtins.fromTOML (builtins.readFile (root + "/Cargo.toml"))).workspace;
  join = parent: child: if parent == "" then child else "${parent}/${child}";
  normalize = path:
    if lib.hasPrefix "/" path then throw "Nix component source needs a repository-relative path: ${path}"
    else lib.concatStringsSep "/" (lib.foldl' (parts: part:
      if part == "" || part == "." then parts
      else if part == ".." then
        if parts == [] then throw "Nix component source leaves the repository: ${path}"
        else lib.init parts
      else parts ++ [ part ]
    ) [] (lib.splitString "/" path));
  inside = parent: path: path == parent || lib.hasPrefix "${parent}/" path;
  entries = path: builtins.readDir (root + "/${path}");
  walk = parent:
    let directory = entries parent;
    in lib.concatMap (name:
      let path = join parent name; type = directory.${name};
      in if type == "directory" then walk path else [{ inherit path type; }]
    ) (builtins.attrNames directory);
  allFiles = lib.concatMap walk [ "packages" "libs" "tools" ];
  hasSymlinks = lib.any (file: file.type == "symlink") allFiles;

  # Cargo member globs use whole directory segments here. Reject new syntax instead
  # of silently dropping a workspace member or an inherited dependency.
  expand = parent: parts:
    if parts == [] then [ parent ] else
    let
      part = builtins.head parts;
      names = if part == "*" then
        builtins.attrNames (lib.filterAttrs (_: type: type == "directory") (entries parent))
      else if lib.any (token: lib.hasInfix token part) [ "*" "?" "[" "\\" ] then
        throw "Unsupported Cargo workspace glob in Nix component source: ${part}"
      else [ part ];
    in lib.concatMap (name: expand (normalize (join parent name)) (builtins.tail parts)) names;
  expandGlob = pattern: expand "" (lib.splitString "/" pattern);
  excluded = lib.concatMap expandGlob (workspace.exclude or []);
  memberDirs = map (dir:
    if builtins.pathExists (root + "/${dir}/Cargo.toml") then dir
    else throw "Cargo workspace member has no manifest: ${dir}"
  ) (builtins.filter (dir: !(builtins.elem dir excluded))
    (lib.concatMap expandGlob workspace.members));
  members = lib.genAttrs memberDirs (dir: {
    inherit dir;
    manifest = builtins.fromTOML (builtins.readFile (root + "/${dir}/Cargo.toml"));
    files = map (file: file.path) (builtins.filter (file: inside dir file.path) allFiles);
  });
  names = builtins.listToAttrs (map (dir: {
    name = members.${dir}.manifest.package.name;
    value = dir;
  }) memberDirs);
  dependencyPaths = member:
    let
      tables = [ member.manifest ] ++ builtins.attrValues (member.manifest.target or {});
      deps = lib.concatMap (table:
        lib.concatMap (kind: lib.mapAttrsToList (name: value: { inherit name value; })
          (table.${kind} or {})) [ "dependencies" "build-dependencies" ]
      ) tables;
    in lib.concatMap (dep:
      let
        inherited = builtins.isAttrs dep.value && (dep.value.workspace or false);
        spec = if inherited then workspace.dependencies.${dep.name} else dep.value;
        dir = normalize (join (if inherited then "" else member.dir) spec.path);
      in if !(builtins.isAttrs spec && spec ? path) then []
      else if members ? ${dir} then [ dir ]
      else throw "Nix component source cannot resolve local dependency ${dir}; add its workspace member"
    ) deps;
  closure = crates: map (node: node.key) (builtins.genericClosure {
    startSet = map (crate: { key = names.${crate}; }) crates;
    operator = node: map (dir: { key = dir; })
      (dependencyPaths members.${node.key} ++ (inputs [ node.key ]).required);
  });

  targetPaths = member:
    let
      manifest = member.manifest;
      automatic = builtins.filter (path:
        builtins.match ''(src/(lib|main)\.rs|build\.rs|(src/bin|examples|tests|benches)/([^/]+\.rs|[^/]+/main\.rs))''
          (lib.removePrefix "${member.dir}/" path) != null
      ) member.files;
      declared = (lib.optional (manifest ? lib) manifest.lib)
        ++ lib.concatMap (kind: manifest.${kind} or []) [ "bin" "example" "test" "bench" ];
      explicit = map (target: normalize (join member.dir target.path))
        (builtins.filter (target: target ? path) declared);
      build = manifest.package.build or true;
      declaredPaths = explicit
        ++ lib.optional (builtins.isString build) (normalize (join member.dir build));
      checked = map (path:
        if builtins.pathExists (root + "/${path}") then path
        else throw "Cargo target has no source: ${path}"
      ) declaredPaths;
    in lib.unique (automatic ++ checked);
  targets = lib.mapAttrs (_: targetPaths) members;
  # Library roots (default or declared); every other target is a binary-like root.
  libPaths = member:
    lib.optional (builtins.elem "${member.dir}/src/lib.rs" member.files) "${member.dir}/src/lib.rs"
    ++ lib.optional (member.manifest ? lib && member.manifest.lib ? path)
      (normalize (join member.dir member.manifest.lib.path));
  libTargets = lib.concatMap (dir: libPaths members.${dir}) memberDirs;
  externalTargets = !hasSymlinks
    && lib.any (dir: lib.any (path: !(inside dir path)) targets.${dir}) memberDirs;
  inputs = import ./source-inputs.nix { inherit lib root normalize inside members audited; };
  fullSource = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions (map (path: root + "/${path}")
      [ "Cargo.toml" "Cargo.lock" "packages" "libs" "tools" ]);
  };
in
{ crates, resources ? [], stubBody ? ''compile_error!("Nix component source omitted a compiled target");''
, libStubBody ? stubBody }:
let
  skipInspection = assert audited.checked; hasSymlinks || externalTargets;
  selected = if skipInspection then [] else closure crates;
  inspected = if skipInspection then { resources = []; opaque = []; }
    else inputs selected;
  fallback = lib.optional hasSymlinks "workspace symlink"
    ++ lib.optional externalTargets "target outside its crate"
    ++ inspected.opaque;
  filtered = fallback == [];
  sourceFiles = [ "Cargo.toml" "Cargo.lock" ]
    ++ map (dir: "${dir}/Cargo.toml") memberDirs
    ++ selected ++ resources ++ inspected.resources;
  stubs = lib.concatMap (dir: targets.${dir})
    (builtins.filter (dir: !(builtins.elem dir selected)) memberDirs);
in {
  src = if !filtered then fullSource else lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions (map (path: root + "/${path}") sourceFiles);
  };
  # Keep the original manifests/lock and all discovered target names. An omitted
  # crate must fail if Cargo unexpectedly compiles it, never become an empty binary.
  postPatch = lib.optionalString (filtered && stubs != []) ''
    mkdir -p -- ${lib.escapeShellArgs (lib.unique (map builtins.dirOf stubs))}
    for target in ${lib.escapeShellArgs (builtins.filter (path: !(builtins.elem path libTargets)) stubs)}; do
      printf '%s\n' ${lib.escapeShellArg stubBody} > "$target"
    done
    for target in ${lib.escapeShellArgs (builtins.filter (path: builtins.elem path libTargets) stubs)}; do
      printf '%s\n' ${lib.escapeShellArg libStubBody} > "$target"
    done
  '';
  scope = {
    inherit filtered fallback selected;
    resources = lib.unique (resources ++ inspected.resources);
  };
}
