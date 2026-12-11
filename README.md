# NixOS configuration panel

A settings window for NixOS, built with GTK 4 and libadwaita.

It is at an early stage. It lets you browse and search every option of your
system: a plain label, what the option does, its type, its default and the file
that declares it. Options your configuration sets show their value and the file
that sets them. Switches, choices, numbers and text can be changed and saved
into a file of the panel's own; applying them is still up to `nixos-rebuild`.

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
        {
          programs.nixos-configuration-panel = {
            enable = true;
            owner = "alice"; # the user who changes the configuration
          };
        }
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

The panel works on a configuration in a folder of its own,
`/var/lib/nixos-configuration-panel`, which the module creates for `owner`,
readable by them alone. On its first start the panel offers to copy the
configuration your system was built from (the flake `/etc/nixos/flake.nix`
points to, else `/etc/nixos`) into it, git history included. To use a folder
you already have instead, name it:

```nix
programs.nixos-configuration-panel.configuration = "/srv/nixos";
```

The folder holds a flake, built for this machine's host name, or a
`configuration.nix`. To show current values, the panel evaluates it with
`nix-instantiate`, as your own user, and keeps the result for the next start.
Only options set in the folder's own files are read, and only plain ones:
switches, numbers, text and lists of those.

Changes are saved to `nixos-configuration-panel/<host name>.json` in that
folder, with a module beside it, `<host name>.nix`, that sets them. Its values
win over hand-written ones and lose to `lib.mkForce`. The panel never edits
your own files: it asks you to add the import yourself and shows the line,
`imports = [ ./nixos-configuration-panel/<host name>.nix ];`. In a git
folder the panel marks its two files with `git add --intent-to-add`, or the
flake would not see them. Saved changes take effect when you rebuild from the
folder, for example `sudo nixos-rebuild switch --flake /var/lib/nixos-configuration-panel#<host name>`.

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
