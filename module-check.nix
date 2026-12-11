# Builds the file the module hands to the panel and the rule that creates its folder, for a
# minimal system.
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
  folderRule = builtins.head (
    builtins.filter (
      package: package.name == "nixos-configuration-panel.conf"
    ) machine.config.systemd.tmpfiles.packages
  );
in
nixpkgs.legacyPackages.${system}.runCommand "nixos-configuration-panel-module-check" { } ''
  grep --quiet '"services.openssh.enable"' ${optionList}
  grep --recursive --quiet "'d' '/var/lib/nixos-configuration-panel' '0700' 'alice'" ${folderRule}
  ln -s ${optionList} $out
''
