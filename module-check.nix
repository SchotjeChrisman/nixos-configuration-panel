# Builds the file the module hands to the panel, for a minimal system.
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
        programs.nixos-configuration-panel.enable = true;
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
in
nixpkgs.legacyPackages.${system}.runCommand "nixos-configuration-panel-module-check" { } ''
  grep --quiet '"services.openssh.enable"' ${optionList}
  ln -s ${optionList} $out
''
