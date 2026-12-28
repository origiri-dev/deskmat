{
  self,
  flake-parts,
  ...
}@inputs:
flake-parts.lib.mkFlake { inherit inputs; } {
  imports = [
    ./base.nix
  ];

  flake.homeManagerModules = rec {
    deskmat = import ./home-module.nix self;
    default = deskmat;
  };

  perSystem =
    { pkgs, craneLib, ... }:
    {
      packages = rec {
        default = deskmat;
        deskmat = pkgs.callPackage ./pkgs/deskmat.nix { inherit craneLib; };
      };
    };
}
