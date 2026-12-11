{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.nixos-configuration-panel;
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
      default = "/etc/nixos";
      example = "/srv/nixos";
      description = ''
        The folder of this system's configuration, which the panel evaluates to show current
        values: a flake (built for this machine's host name) or a folder with `configuration.nix`.
        As with nixos-rebuild, a `flake.nix` that is a symlink leads to the folder it points into.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ cfg.package ];

    environment.etc."nixos-configuration-panel/configuration".text = cfg.configuration;

    # The panel browses the options of this very system. NixOS only builds the
    # list when its own documentation is on.
    environment.etc."nixos-configuration-panel/options.json" = lib.mkIf config.documentation.nixos.enable {
      source = "${config.system.build.manual.optionsJSON}/share/doc/nixos/options.json";
    };
  };
}
