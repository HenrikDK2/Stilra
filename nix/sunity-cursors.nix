{ lib, stdenvNoCC, fetchFromGitHub }:

let
  rev = "919a16a3aab85102f530e991db8cfeec2963cf98";
in stdenvNoCC.mkDerivation {
  pname = "sunity-cursors";
  version = "unstable-2024-09-29";

  src = fetchFromGitHub {
    owner = "alvatip";
    repo = "Sunity-cursors";
    inherit rev;
    hash = "sha256-7aNHuPb4xLeFICxLciXjU7i8NUf0K9wzbkPrReOH/bo=";
  };

  dontBuild = true;
  installPhase = ''
    runHook preInstall
    install -d "$out/share/icons"
    cp -a Sunity-cursors "$out/share/icons/"
    install -Dm644 COPYING "$out/share/licenses/sunity-cursors/COPYING"
    install -Dm644 README.md "$out/share/doc/sunity-cursors/README.md"
    printf '%s\n' 'https://github.com/alvatip/Sunity-cursors/tree/${rev}' \
      > "$out/share/doc/sunity-cursors/SOURCE"
    runHook postInstall
  '';

  meta = {
    description = "Dark Sunity cursor theme by alvatip";
    homepage = "https://github.com/alvatip/Sunity-cursors";
    license = lib.licenses.gpl3Only;
    platforms = lib.platforms.linux;
  };
}
