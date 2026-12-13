# Builds the file the module hands to the panel, the rule that creates its folder and the
# polkit action of its root helper, for a minimal system.
{
  nixpkgs,
  system,
  module,
}:

let
  machine = nixpkgs.lib.nixosSystem {
    modules = [
      module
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
  grep --recursive --quiet "'d' '/var/lib/nixos-configuration-panel' '0700' 'alice'" ${folderRule}
  grep --quiet '<annotate key="org.freedesktop.policykit.exec.path">/nix/store/.*/lib/nixos-configuration-panel/activate</annotate>' ${activatePolicy}
  ln -s ${optionList} $out
''
