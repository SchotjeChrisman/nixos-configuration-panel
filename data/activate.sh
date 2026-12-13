#!/bin/sh
# Makes a built NixOS system active, as nixos-rebuild does after building:
# sets the system profile to it, then switches to it now or at the next boot.
# The panel runs this as root through pkexec, so it trusts neither its
# arguments nor its environment: every program gets a fixed environment of
# its own and is named by its full path.
set -eu
# A shell started as `sh` imports functions from its environment, which could
# stand in for the builtins used below; unset is a special builtin and cannot.
unset -f echo printf test '['

tools=/run/current-system/sw/bin
locale_archive=/run/current-system/sw/lib/locale/locale-archive
# Nix's base-32 alphabet, which store path hashes are written in.
hash_character='[0123456789abcdfghijklmnpqrsvwxyz]'
hash_length=32

refuse() {
  echo "$1" >&2
  exit 2
}

# pkexec reports its own failures as 126 and 127, so the panel must never
# see those from here.
run() {
  status=0
  "$@" || status=$?
  case $status in
  0) ;;
  126 | 127) exit 1 ;;
  *) exit "$status" ;;
  esac
}

[ $# -eq 2 ] || refuse "usage: $0 switch|boot /nix/store/<hash>-nixos-system-<name>"
action=$1
system=$2

case $action in
switch | boot) ;;
*) refuse "not switch or boot: $action" ;;
esac

hash=
i=0
while [ $i -lt $hash_length ]; do
  hash=$hash$hash_character
  i=$((i + 1))
done
name=${system#/nix/store/}
case $name in
"$system" | */* | .*) refuse "not a path in /nix/store: $system" ;;
*[!A-Za-z0-9+._?=-]*) refuse "not a store path name: $system" ;;
esac
case $name in
$hash-nixos-system-*) ;;
*) refuse "not a NixOS system: $system" ;;
esac
if [ ! -d "$system" ] || [ -L "$system" ] || [ ! -f "$system/bin/switch-to-configuration" ] || [ ! -x "$system/bin/switch-to-configuration" ] || [ ! -f "$system/nixos-version" ]; then
  refuse "not a built NixOS system: $system"
fi

# One activation at a time: an overlapping call would move the profile while
# this one switches. The lock is released when the helper exits.
exec 9>/run/nixos-configuration-panel-activate.lock
run "$tools/flock" 9

run "$tools/env" -i PATH="$tools" \
  "$tools/nix-env" -p /nix/var/nix/profiles/system --set "$system"

# Outside systemd (a container, say) the switch runs directly, as nixos-rebuild does.
if [ ! -d /run/systemd/system ]; then
  run "$tools/env" -i PATH="$tools" NIXOS_INSTALL_BOOTLOADER=0 LOCALE_ARCHIVE="$locale_archive" \
    "$system/bin/switch-to-configuration" "$action"
  exit 0
fi
run "$tools/env" -i PATH="$tools" NIXOS_INSTALL_BOOTLOADER=0 LOCALE_ARCHIVE="$locale_archive" \
  "$tools/systemd-run" -E LOCALE_ARCHIVE -E NIXOS_INSTALL_BOOTLOADER \
  --collect --no-ask-password --pipe --quiet --service-type=exec \
  --unit=nixos-rebuild-switch-to-configuration \
  "$system/bin/switch-to-configuration" "$action"
