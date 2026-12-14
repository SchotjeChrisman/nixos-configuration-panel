{
  config,
  options,
  lib,
  pkgs,
  modulesPath,
  ...
}:

let
  cfg = config.programs.nixos-configuration-panel;

  nixpkgsSource = dirOf (dirOf modulesPath);

  optionList = pkgs.nixosOptionsDoc {
    options = builtins.removeAttrs options [ "_module" ];
    # An option of the user's own without a description must not fail the system build.
    warningsAreErrors = false;
    # The panel tells NixOS's own options from the user's by these relative paths.
    transformOptions =
      option:
      option
      // {
        declarations = map (
          declaration: lib.removePrefix "${toString nixpkgsSource}/" (toString declaration)
        ) option.declarations;
      };
  };
in
{
  options.programs.nixos-configuration-panel = {
    enable = lib.mkEnableOption "the NixOS configuration panel";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.callPackage ./package.nix { };
      defaultText = lib.literalExpression "pkgs.callPackage ./package.nix { }";
      description = "The panel package to install.";
    };

    configuration = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/nixos-configuration-panel";
      example = "/srv/nixos";
      description = ''
        The folder of the configuration the panel reads and changes: a flake (built for this
        machine's host name) or a folder with `configuration.nix`. On its first start the panel
        offers to copy the configuration this system was built from into it. The panel writes
        its values to `nixos-configuration-panel/<host name>.json` and `.nix` in this folder,
        and the configuration has to import that `.nix` file.
      '';
    };

    owner = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "alice";
      description = ''
        The user who changes the configuration with the panel. When set, the folder named by
        `configuration` is created for this user, readable by them alone; an existing folder
        is given to them. Leave it unset to manage the folder yourself.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.etc."nixos-configuration-panel/configuration".text = cfg.configuration;

    systemd.tmpfiles.settings.nixos-configuration-panel = lib.mkIf (cfg.owner != null) {
      ${cfg.configuration}.d = {
        user = cfg.owner;
        mode = "0700";
      };
    };

    # The panel browses the options of this very system, its own modules included.
    # Built from this evaluation rather than taken from the manual, whose separate,
    # stripped-down evaluation fails on modules whose defaults read other options.
    environment.etc."nixos-configuration-panel/options.json".source =
      "${optionList.optionsJSON}/share/doc/nixos/options.json";
  };
}
