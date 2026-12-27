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
        default = deskmat;
        deskmat = pkgs.callPackage ./pkgs/deskmat.nix { inherit craneLib; };
      };
    };
}
