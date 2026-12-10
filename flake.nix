{
  description = "A settings window for NixOS options";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forEachSystem = perSystem: nixpkgs.lib.genAttrs systems (system: perSystem system);
    in
    {
      packages = forEachSystem (system: {
        default = nixpkgs.legacyPackages.${system}.callPackage ./package.nix { };
      });

      overlays.default = final: _previous: {
        nixos-configuration-panel = final.callPackage ./package.nix { };
      };

      nixosModules.default = ./module.nix;

      devShells = forEachSystem (system: {
        default = nixpkgs.legacyPackages.${system}.mkShell {
          inputsFrom = [ self.packages.${system}.default ];
          packages = with nixpkgs.legacyPackages.${system}; [
            clippy
            rustfmt
          ];
        };
      });

      checks = forEachSystem (system: {
        package = self.packages.${system}.default;
        module = import ./module-check.nix {
          inherit nixpkgs system;
          module = self.nixosModules.default;
        };
      });
    };
}
