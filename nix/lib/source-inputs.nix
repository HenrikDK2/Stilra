{ lib, root, normalize, inside, members, audited }:
let
  matches = pattern: text: builtins.filter builtins.isList (builtins.split pattern text);
  includeCandidate = ''(include_str|include_bytes|include)[[:space:]]*(!|/[/*])'';
  includeCall = ''(include_str|include_bytes|include)[[:space:]]*![[:space:]]*\(([^)]*)\)'';
  protocolToken = ''(generate_interfaces|generate_client_code|generate_server_code)'';
  protocolCall = protocolToken + ''[[:space:]]*![[:space:]]*\(([^)]*)\)'';
  pathCandidate = ''#[[:space:]]*(![[:space:]]*)?[[][[:space:]]*(r#)?path([[:space:]]|=|/)'';
  # POSIX extended expressions reject escaped closing brackets/braces.
  pathCall = ''#[[:space:]]*[[][[:space:]]*path[[:space:]]*=[[:space:]]*"([^"\\]+)"[[:space:]]*[]]'';
  literal = argument: builtins.match ''[[:space:]]*"([^"\\]+)"[[:space:]]*,?[[:space:]]*'' argument;
  # The two conditional attributes that cannot synthesize a path: test derives and
  # non-test lint levels. Their argument sets admit no `=`, string or comment.
  testDerive = ''test[[:space:]]*,[[:space:]]*derive[[:space:]]*[(][[:space:]]*Debug[[:space:]]*(,[[:space:]]*PartialEq[[:space:]]*)?[)]'';
  lintDeny = ''not[[:space:]]*[(][[:space:]]*test[[:space:]]*[)][[:space:]]*,[[:space:]]*deny[[:space:]]*[(][a-z_:,[:space:]]*[)]'';
  simpleCfgAttr = ''cfg_attr[[:space:]]*[(][[:space:]]*(${testDerive}|${lintDeny})[[:space:]]*[)]'';
  # Audited dynamic readers (nix/lib/audited-hashes.nix): the log script uses the
  # explicit Nix revision, the private shader macro embeds only files in its own
  # directory. A changed file fails evaluation until its hash is re-pinned.
  isAudited = path: audited.hashes ? ${path} && audited.verify path;
  owners = path: builtins.filter (dir: inside dir path) (builtins.attrNames members);
  inspect = member: path:
    let
      text = builtins.readFile (root + "/${path}");
      # Every guarded expression requires its literal token anywhere in the file.
      # Keep the complete text for matches, including whitespace and comments.
      scan = token:
        let present = builtins.replaceStrings [ token ] [ "" ] text != text;
        in pattern: if present then matches pattern text else [];
      includes = scan "include";
      protocolsIn = scan "generate_";
      attributesIn = scan "path";
      cfg = scan "cfg_attr";
      calls = includes includeCall;
      protocols = protocolsIn protocolCall;
      attributes = attributesIn pathCall;
      arguments = map (call: literal (builtins.elemAt call 1)) calls;
      protocolArguments = map (call: literal (builtins.elemAt call 1)) protocols;
      rustInputs = map (call: literal (builtins.elemAt call 1))
        (builtins.filter (call: builtins.head call == "include") calls) ++ attributes;
      unusualModule = lib.any (input: input != null && !(lib.hasSuffix ".rs" (builtins.head input))) rustInputs;
      namedIncludes = builtins.filter (call: builtins.head call != "include") calls;
      complete = builtins.length calls == builtins.length (includes includeCandidate)
        && builtins.length namedIncludes == builtins.length (includes ''(include_str|include_bytes)'')
        && builtins.length protocols == builtins.length (protocolsIn protocolToken)
        && builtins.length attributes == builtins.length (attributesIn pathCandidate)
        && lib.all (argument: argument != null) (arguments ++ protocolArguments);
      paths = map (input: { base = builtins.dirOf path; value = builtins.head input; }) (arguments ++ attributes)
        # wayland-scanner resolves its literal path from CARGO_MANIFEST_DIR.
        ++ map (input: { base = member.dir; value = builtins.head input; }) protocolArguments;
      resolved = map (input: builtins.tryEval
        (if lib.hasPrefix "/" input.value then throw "absolute include" else
          normalize "${input.base}/${input.value}")
      ) paths;
      known = lib.all (input: input.success
        && builtins.pathExists (root + "/${input.value}")
        # An external Rust module may load relative siblings. Retain its complete
        # owning crate and dependencies, never just the single included file.
        && (!(lib.hasSuffix ".rs" input.value) || owners input.value != [])
      ) resolved;
      # Comments may separate attribute tokens, and cfg_attr can synthesize path.
      # Treat forms outside the literal parser as opaque, including false positives.
      # Only the bounded forms above are transparent. Count tokens against them;
      # whole-file wildcard alternation stalled here.
      opaqueAttribute = matches ''#[[:space:]]*(![[:space:]]*)?([[][[:space:]]*)?/[/*]'' text != []
        || builtins.length (cfg "cfg_attr") != builtins.length (cfg simpleCfgAttr);
      includeAlias = includes ''(::|[{]|,)[[:space:]]*(r#)?include[[:space:]]*(as|,|;|[}])'' != []
        || includes ''include[[:space:]]+as([[:space:]]|/)'' != [];
    in if isAudited path then { resources = []; opaque = []; required = []; }
    else if !complete || !known || opaqueAttribute || includeAlias || unusualModule then {
      resources = [];
      opaque = [ "unresolved Rust input: ${path}" ];
      required = [];
    } else {
      resources = map (input: input.value) resolved;
      opaque = [];
      required = lib.concatMap (input:
        lib.optionals (lib.hasSuffix ".rs" input.value && !(inside member.dir input.value))
          (owners input.value)
      ) resolved;
    };
  memberInputs = lib.mapAttrs (_: member:
    let
      rustFiles = builtins.filter (path: lib.hasSuffix ".rs" path) member.files;
      inspected = map (inspect member) rustFiles;
      build = member.manifest.package.build or true;
      script = if builtins.isString build then normalize "${member.dir}/${build}" else "${member.dir}/build.rs";
      dynamicBuild = build != false && builtins.pathExists (root + "/${script}") && !(isAudited script);
      libPath = normalize "${member.dir}/${member.manifest.lib.path or "src/lib.rs"}";
      procMacro = (member.manifest.lib.proc-macro or false) && !(isAudited libPath);
      declared = lib.optional (member.manifest ? lib) member.manifest.lib
        ++ lib.concatMap (kind: member.manifest.${kind} or []) [ "bin" "example" "test" "bench" ];
      unusualTarget = lib.any (target: target ? path && !(lib.hasSuffix ".rs" target.path)) declared;
    in {
      resources = lib.concatMap (result: result.resources) inspected;
      required = lib.concatMap (result: result.required) inspected;
      opaque = lib.concatMap (result: result.opaque) inspected
        ++ lib.optional dynamicBuild "unreviewed build script: ${script}"
        ++ lib.optional procMacro "workspace procedural macro: ${member.dir}"
        ++ lib.optional unusualTarget "nonstandard Rust target: ${member.dir}";
    }
  ) members;
in selected: {
  resources = lib.unique (lib.concatMap (dir: memberInputs.${dir}.resources) selected);
  opaque = lib.unique (lib.concatMap (dir: memberInputs.${dir}.opaque) selected);
  required = lib.unique (lib.concatMap (dir: memberInputs.${dir}.required) selected);
}
