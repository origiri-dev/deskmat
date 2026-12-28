# Home Manager module: installs deskmat, and runs it with the session if asked to.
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
        Whether to start deskmat as a user service with
        {option}`wayland.systemd.target`. That is every graphical session by
        default; to have it in Hyprland only, start `deskmat` from there.
      '';
    };
  };

  # The configuration is not an option here: the settings window writes the
  # file, which it could not if it were a link into the store.
  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];

    systemd.user.services.deskmat = lib.mkIf cfg.systemd.enable {
      Unit = {
        Description = "deskmat desktop shell";
        PartOf = [ config.wayland.systemd.target ];
        After = [ config.wayland.systemd.target ];
        ConditionEnvironment = "WAYLAND_DISPLAY";
      };
      Service = {
        ExecStart = lib.getExe cfg.package;
        Restart = "on-failure";
        RestartSec = 1;
        # Applications started from the launcher outlive the shell.
        KillMode = "process";
      };
      Install.WantedBy = [ config.wayland.systemd.target ];
    };
  };
}
