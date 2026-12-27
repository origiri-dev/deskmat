{
  self,
  flake-parts,
  ...
}@inputs:
flake-parts.lib.mkFlake { inherit inputs; } {
  imports = [
    ./base.nix
  ];

  flake.homeModules.default = import ./home-module.nix self;

  perSystem =
    { pkgs, craneLib, ... }:
    {
      packages = rec {
        default = deskmat;
        deskmat = pkgs.callPackage ./pkgs/deskmat.nix { inherit craneLib; };
      };
    };
}
