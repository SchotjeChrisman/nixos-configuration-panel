//! What making another system active would change, worked out as the user:
//! package versions, services, and whether a restart is needed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::build::strip_colours;

pub const RUNNING_SYSTEM: &str = "/run/current-system";
pub const BOOTED_SYSTEM: &str = "/run/booted-system";
/// The parts of a system that only take effect at boot.
const BOOT_PARTS: [&str; 3] = ["kernel", "initrd", "kernel-modules"];
const UNIT_FOLDER: &str = "etc/systemd/system";

#[derive(Debug, Default, PartialEq)]
pub struct SystemDiff {
    /// Lines of `nix store diff-closures`, such as `firefox: 132.0 → 133.0, +1.2 MiB`.
    pub packages: Vec<String>,
    pub services: ServiceChanges,
    pub needs_restart: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct ServiceChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

/// Compares the running system with `new`. Reads only, so it runs as the user.
pub fn compare(new: &Path) -> Result<SystemDiff, String> {
    let running = Path::new(RUNNING_SYSTEM);
    let output = Command::new("nix")
        .args(["--extra-experimental-features", "nix-command"])
        .args(["store", "diff-closures"])
        .arg(running)
        .arg(new)
        .output()
        .map_err(|error| format!("nix could not be started: {error}"))?;
    if !output.status.success() {
        return Err(strip_colours(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(SystemDiff {
        packages: package_lines(&String::from_utf8_lossy(&output.stdout)),
        services: service_changes(&units(running), &units(new)),
        needs_restart: needs_restart(Path::new(BOOTED_SYSTEM), new),
    })
}

fn package_lines(output: &str) -> Vec<String> {
    strip_colours(output)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect()
}

/// Service names and the unit files they lead to.
fn units(system: &Path) -> BTreeMap<String, PathBuf> {
    let Ok(entries) = std::fs::read_dir(system.join(UNIT_FOLDER)) else {
        return BTreeMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let target = std::fs::canonicalize(entry.path()).ok()?;
            name.ends_with(".service").then_some((name, target))
        })
        .collect()
}

/// A changed unit file is restarted or reloaded when the system is switched to.
fn service_changes(
    old: &BTreeMap<String, PathBuf>,
    new: &BTreeMap<String, PathBuf>,
) -> ServiceChanges {
    let short = |name: &String| name.trim_end_matches(".service").to_string();
    ServiceChanges {
        added: new
            .keys()
            .filter(|name| !old.contains_key(*name))
            .map(short)
            .collect(),
        removed: old
            .keys()
            .filter(|name| !new.contains_key(*name))
            .map(short)
            .collect(),
        changed: new
            .iter()
            .filter(|(name, target)| old.get(*name).is_some_and(|old| old != *target))
            .map(|(name, _)| short(name))
            .collect(),
    }
}

fn needs_restart(booted: &Path, new: &Path) -> bool {
    BOOT_PARTS.iter().any(|part| {
        std::fs::canonicalize(booted.join(part)).ok() != std::fs::canonicalize(new.join(part)).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(entries: &[(&str, &str)]) -> BTreeMap<String, PathBuf> {
        entries
            .iter()
            .map(|(name, target)| (name.to_string(), PathBuf::from(target)))
            .collect()
    }

    #[test]
    fn sorts_services_into_added_removed_and_changed() {
        let old = units(&[
            ("sshd.service", "/nix/store/a-unit-sshd.service"),
            ("cups.service", "/nix/store/b-unit-cups.service"),
            ("nscd.service", "/nix/store/c-unit-nscd.service"),
        ]);
        let new = units(&[
            ("sshd.service", "/nix/store/d-unit-sshd.service"),
            ("nscd.service", "/nix/store/c-unit-nscd.service"),
            ("tailscaled.service", "/nix/store/e-unit-tailscaled.service"),
        ]);

        assert_eq!(
            service_changes(&old, &new),
            ServiceChanges {
                added: vec!["tailscaled".into()],
                removed: vec!["cups".into()],
                changed: vec!["sshd".into()],
            }
        );
    }

    #[test]
    fn keeps_each_package_line_without_colours() {
        let output = "\u{1b}[1mfirefox\u{1b}[0m: 132.0 → 133.0, \u{1b}[31;1m+1.2 MiB\u{1b}[0m\n\nzlib: ∅ → 1.3\n";

        assert_eq!(
            package_lines(output),
            ["firefox: 132.0 → 133.0, +1.2 MiB", "zlib: ∅ → 1.3"]
        );
    }
}
