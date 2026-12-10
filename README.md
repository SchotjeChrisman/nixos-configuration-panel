# NixOS configuration panel

A settings window for NixOS, built with GTK 4 and libadwaita.

It is at an early stage. Today it lets you browse and search every option of
your system: a plain label, what the option does, its type, its default and
the file that declares it. It does not yet show the values your configuration
sets, and it changes nothing.

## Install

The panel is a flake with a package and a NixOS module. It is built against
NixOS 26.05 and needs libadwaita 1.9 or newer.

```nix
{
  inputs.nixos-configuration-panel = {
    url = "github:SchotjeChrisman/nixos-configuration-panel";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, nixos-configuration-panel, ... }: {
    nixosConfigurations.my-machine = nixpkgs.lib.nixosSystem {
      modules = [
        nixos-configuration-panel.nixosModules.default
        { programs.nixos-configuration-panel.enable = true; }
      ];
    };
  };
}
```

The module installs the panel and links the option list of your system to
`/etc/nixos-configuration-panel/options.json`, which is what the panel reads.
NixOS builds that list as part of its own documentation, so
`documentation.nixos.enable` has to stay on. The list holds the options of
NixOS itself; to include the options of your own modules, also set
`documentation.nixos.includeAllModules = true`.

To try the panel without installing it, give it any `options.json`:

```sh
nix run github:SchotjeChrisman/nixos-configuration-panel -- path/to/options.json
```

## Develop

```sh
nix develop        # a shell with the Rust toolchain, GTK 4 and libadwaita
cargo test
nix flake check    # builds the package and checks the module on a minimal system
```

## Licence

MIT, see [LICENSE](LICENSE).
