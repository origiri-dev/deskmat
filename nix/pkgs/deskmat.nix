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
}:
let
  commonArgs = {
    src = ../..;
    pname = "deskmat";
    version = "0.1.0";
    strictDeps = true;

    # The shell starts `deskmat-settings` from beside itself, and `deskmatctl`
    # controls it: they belong together.
    cargoExtraArgs = "--locked -p deskmat -p deskmat-settings -p deskmatctl";

    nativeBuildInputs = [ pkg-config ];

    buildInputs = [
      fontconfig
      freetype
      wayland
      libxkbcommon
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
        $out/bin/deskmat $out/bin/deskmat-settings
    '';

    meta = {
      description = "The origiri desktop shell for Hyprland";
      mainProgram = "deskmat";
      license = with lib.licenses; [
        mit
        asl20
      ];
      platforms = lib.platforms.linux;
    };
  }
)
