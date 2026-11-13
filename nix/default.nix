{
  flake-parts,
  ...
}@inputs:
flake-parts.lib.mkFlake { inherit inputs; } {
  imports = [
    ./base.nix
  ];

  perSystem =
    { pkgs, craneLib, ... }:
    {
      packages = rec {
        default = shlo;
        shlo = pkgs.callPackage ./pkgs/shlo.nix { inherit craneLib; };
      };
    };
}
