# Home Manager module: runs deskmat with the graphical session.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.deskmat;
in
{
  options.programs.deskmat = {
    enable = lib.mkEnableOption "the deskmat desktop shell";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.deskmat;
      defaultText = lib.literalExpression "deskmat.packages.\${system}.deskmat";
      description = "The deskmat package to use.";
    };
  };

  # The configuration is not an option here: the settings window writes the
  # file, which it could not if it were a link into the store.
  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    systemd.user.services.deskmat = {
      Unit = {
        Description = "deskmat desktop shell";
        PartOf = [ "graphical-session.target" ];
        After = [ "graphical-session.target" ];
        ConditionEnvironment = "WAYLAND_DISPLAY";
      };
      Service = {
        ExecStart = lib.getExe cfg.package;
        Restart = "on-failure";
        RestartSec = 1;
        # Applications started from the launcher outlive the shell.
        KillMode = "process";
      };
      Install.WantedBy = [ "graphical-session.target" ];
    };
  };
}
