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
    deskmat = import ./modules/home-manager.nix self;
    default = deskmat;
  };

  flake.nixosModules = rec {
    deskmat = import ./modules/nixos.nix self;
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
