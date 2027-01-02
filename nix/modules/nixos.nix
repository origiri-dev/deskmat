# NixOS module: installs deskmat, and runs it as a user service if asked to.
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

    systemd.enable = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Whether to start deskmat as a systemd user service with
        `graphical-session.target`. To have it in Hyprland only, start
        `deskmat` from there instead.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    systemd.user.services.deskmat = lib.mkIf cfg.systemd.enable {
      description = "deskmat desktop shell";
      # Keep the PATH imported into the user manager so the launcher can start
      # apps from the user and system profiles instead of NixOS's coreutils-only
      # default service PATH.
      enableDefaultPath = false;
      wantedBy = [ "graphical-session.target" ];
      partOf = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      unitConfig.ConditionEnvironment = "WAYLAND_DISPLAY";
      serviceConfig = {
        ExecStart = lib.getExe cfg.package;
        Restart = "on-failure";
        RestartSec = 1;
        # Applications started from the launcher outlive the shell.
        KillMode = "process";
      };
    };
  };
}
