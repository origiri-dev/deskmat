{
  lib,
  craneLib,
  stdenv,

  #= Dependencies
  pkg-config,
  fontconfig,
  freetype,
  wayland,
  libxkbcommon,
  libGL,
  mesa,
  llvmPackages,
}:
let
  src = ../..;
  commonArgs = {
    inherit src;
    pname = "deskmat";
    version = "0.1.0";

    cargoExtraArgs = "-p deskmat";

    nativeBuildInputs = [
      pkg-config
      llvmPackages.libclang
    ];

    buildInputs = [
      fontconfig
      freetype
      wayland
      libxkbcommon
      libGL
      mesa
    ];
  };
  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
in
craneLib.buildPackage (
  commonArgs
  // {
    inherit cargoArtifacts;
    doCheck = false;

    meta = {
      description = "Modern Wayland desktop shell for Hyprland built with Slint";
      mainProgram = "deskmat";
      license = lib.licenses.unfree;
    };
  }
)
