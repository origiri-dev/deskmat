{
  lib,
  craneLib,

  #= Dependencies
  pkg-config,
  patchelf,
  fontconfig,
  freetype,
  wayland,
  libxkbcommon,
  linux-pam,
}:
let
  commonArgs = {
    # Only what the build reads, so that nothing else makes it anew.
    src = lib.fileset.toSource {
      root = ../..;
      fileset = lib.fileset.unions [
        ../../Cargo.toml
        ../../Cargo.lock
        ../../apps
        ../../crates
      ];
    };
    pname = "deskmat";
    inherit ((lib.importTOML ../../Cargo.toml).workspace.package) version;
    strictDeps = true;

    # The shell starts `deskmat-settings` and `deskmat-lock` from beside
    # itself, and `deskmatctl` controls it: they belong together.
    cargoExtraArgs = "--locked -p deskmat -p deskmat-lock -p deskmat-settings -p deskmatctl";

    nativeBuildInputs = [ pkg-config ];

    buildInputs = [
      fontconfig
      freetype
      wayland
      libxkbcommon
      linux-pam
    ];
  };
  cargoArtifacts = craneLib.buildDepsOnly commonArgs;

  # Opened at run time, so nothing links them: winit does so in the settings,
  # and has the shell, built along with them, do the same.
  openedLibraries = [
    wayland
    libxkbcommon
  ];
in
craneLib.buildPackage (
  commonArgs
  // {
    inherit cargoArtifacts;
    doCheck = false;

    nativeBuildInputs = commonArgs.nativeBuildInputs ++ [ patchelf ];

    # After the fixup phase, which drops paths that nothing links.
    postFixup = ''
      patchelf --add-rpath "${lib.makeLibraryPath openedLibraries}" \
        $out/bin/deskmat $out/bin/deskmat-lock $out/bin/deskmat-settings
    '';

    meta = {
      description = "The origiri desktop shell for Hyprland";
      homepage = "https://github.com/origiri-dev/deskmat";
      mainProgram = "deskmat";
      license = with lib.licenses; [
        mit
        asl20
      ];
      platforms = lib.platforms.linux;
    };
  }
)
