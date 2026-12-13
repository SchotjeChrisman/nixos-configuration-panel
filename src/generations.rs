//! The system's generations, read from the profile's links as the user:
//! `nix-env --list-generations` would need root to lock the profile.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::system_diff::RUNNING_SYSTEM;

const PROFILES: &str = "/nix/var/nix/profiles";
const PROFILE: &str = "system";

#[derive(Debug, Clone)]
pub struct Generation {
    pub number: u32,
    /// The system in the store the generation points to.
    pub system: PathBuf,
    pub created: Option<SystemTime>,
    pub nixos_version: Option<String>,
    pub kernel_version: Option<String>,
    /// The one the next boot starts.
    pub is_default: bool,
    pub is_running: bool,
}

/// Newest first.
pub fn list() -> Result<Vec<Generation>, String> {
    let folder = Path::new(PROFILES);
    let entries = std::fs::read_dir(folder).map_err(|error| format!("{PROFILES}: {error}"))?;
    let default = std::fs::read_link(folder.join(PROFILE)).ok();
    let running = std::fs::canonicalize(RUNNING_SYSTEM).ok();
    let mut generations: Vec<Generation> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let number = generation_number(&name)?;
            let system = std::fs::canonicalize(entry.path()).ok()?;
            Some(Generation {
                number,
                created: entry.metadata().and_then(|meta| meta.modified()).ok(),
                nixos_version: std::fs::read_to_string(system.join("nixos-version"))
                    .ok()
                    .map(|text| text.trim().to_string()),
                kernel_version: kernel_version(&system),
                is_default: default.as_deref() == Some(Path::new(&name)),
                is_running: running.as_ref() == Some(&system),
                system,
            })
        })
        .collect();
    generations.sort_by_key(|generation| std::cmp::Reverse(generation.number));
    Ok(generations)
}

/// `system-12-link` is generation 12.
fn generation_number(file_name: &str) -> Option<u32> {
    file_name
        .strip_prefix(PROFILE)?
        .strip_prefix('-')?
        .strip_suffix("-link")?
        .parse()
        .ok()
}

fn kernel_version(system: &Path) -> Option<String> {
    let mut versions = std::fs::read_dir(system.join("kernel-modules/lib/modules")).ok()?;
    versions.next()?.ok()?.file_name().into_string().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_number_from_the_link_name() {
        assert_eq!(generation_number("system-12-link"), Some(12));
        assert_eq!(generation_number("system"), None);
        assert_eq!(generation_number("system-12"), None);
        assert_eq!(generation_number("default-3-link"), None);
        assert_eq!(generation_number("system-x-link"), None);
    }
}
