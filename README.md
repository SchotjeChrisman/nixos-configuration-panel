# NixOS configuration panel

A settings window for NixOS, built with GTK 4 and libadwaita.

It is at an early stage. It lets you browse and search every option of your
system: a plain label, what the option does, its type, its default and the file
that declares it. Options your configuration sets show their value and the file
that sets them. Switches, choices, numbers and text can be changed and saved
into a file of the panel's own, then built, compared with the running system
and made active. Earlier generations can be used again.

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
`documentation.nixos.includeAllModules = true`. Their groups are then listed
first in the sidebar, under "Your modules".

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
win over hand-written ones and lose to `lib.mkForce`. Lists are the exception:
entries added in the panel join the list's other entries, which stay where they
are written. A list set only by its default gets the default's entries copied
in, since the panel's entries replace a default. An option without a control,
such as a package or an attribute set, can be set as Nix text, which may use
`pkgs`, `lib` and `config`; the panel checks that it parses before it is set.
Named entries, such as the users in `users.users`, are listed on their group's
page; a new one is added by name and exists once one of its options is set.
The panel asks you to add
the import and shows the line,
`imports = [ ./nixos-configuration-panel/<host name>.nix ];`. With "Add It for
Me" the panel adds it to the top-level `imports` of the folder's
`configuration.nix` itself, changing nothing else in the file; a file of another
shape is left to you. It edits no other file of yours. In a git
folder the panel marks its two files with `git add --intent-to-add`, or the
flake would not see them.

## Applying changes

The Changes page lists what the panel has changed since the system the next
boot starts: the panel's module puts its values into every system it builds
(`/etc/nixos-configuration-panel/values.json`), so going back to a generation
brings that generation's values back as the point of comparison. Discard
Changes returns the panel's options to those values. Build runs `nix build` as your own user, with a progress bar; nothing
becomes active yet. The result shows which services would start, stop or
restart, which packages change version, and whether a restart is needed (a new
kernel or initrd). A failed build shows Nix's error and its log.

Switch Now and Apply on Next Boot make exactly the system that was built
active. That one step needs root: the panel starts a small helper of its own
through `pkexec`, so the desktop asks for an administrator's password. The
helper accepts only a built NixOS system in `/nix/store`, sets the system
profile to it and runs its `switch-to-configuration`, as `nixos-rebuild` does.
This needs `security.polkit.enable` (on in the usual desktops) and a running
polkit authentication agent; without one, the panel shows the two commands to
run in a terminal instead.

The Generations page lists the system profile's generations, which one is
running and which one the next boot starts. Opening an earlier one shows what
going back would change, and the same helper makes it active again as a new
generation.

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
