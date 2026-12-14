# Builds the file the module hands to the panel, the rule that creates its folder and the
# polkit action of its root helper, for a minimal system with one module of its own.
{
  nixpkgs,
  system,
  module,
}:

let
  machine = nixpkgs.lib.nixosSystem {
    modules = [
      module
      (
        { lib, ... }:
        {
          options.example.greeting = lib.mkOption {
            type = lib.types.str;
            default = "hello";
            description = "An option of the system's own.";
          };
        }
      )
      {
        programs.nixos-configuration-panel = {
          enable = true;
          owner = "alice";
        };
        security.polkit.enable = true;
        nixpkgs.hostPlatform = system;
        boot.loader.grub.enable = false;
        fileSystems."/" = {
          device = "none";
          fsType = "tmpfs";
        };
        system.stateVersion = "26.05";
      }
    ];
  };
  optionList = machine.config.environment.etc."nixos-configuration-panel/options.json".source;
  activatePolicy = "${machine.config.system.path}/share/polkit-1/actions/io.github.schotjechrisman.NixosConfigurationPanel.activate.policy";
  folderRule = builtins.head (
    builtins.filter (
      package: package.name == "nixos-configuration-panel.conf"
    ) machine.config.systemd.tmpfiles.packages
  );
in
nixpkgs.legacyPackages.${system}.runCommand "nixos-configuration-panel-module-check" { } ''
  grep --quiet '"services.openssh.enable"' ${optionList}
  grep --quiet '"example.greeting"' ${optionList}
  grep --quiet '"nixos/modules/services/networking/ssh/sshd.nix"' ${optionList}
  grep --recursive --quiet "'d' '/var/lib/nixos-configuration-panel' '0700' 'alice'" ${folderRule}
  grep --quiet '<annotate key="org.freedesktop.policykit.exec.path">/nix/store/.*/lib/nixos-configuration-panel/activate</annotate>' ${activatePolicy}
  ln -s ${optionList} $out
''
