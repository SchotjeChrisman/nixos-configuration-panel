//! The first start: the panel's folder is empty, and the configuration the
//! system was built from is copied into it.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::configuration;

/// Where nixos-rebuild looks when it is given no folder.
const SYSTEM_FOLDER: &str = "/etc/nixos";

pub fn holds_configuration(folder: &Path) -> bool {
    folder.join("flake.nix").exists() || folder.join("configuration.nix").exists()
}

/// The configuration nixos-rebuild would build, if there is one.
pub fn suggested_source() -> Option<PathBuf> {
    Some(configuration::flake_folder(Path::new(SYSTEM_FOLDER)))
        .filter(|folder| holds_configuration(folder))
}

/// Copies the whole folder, `.git` included, so history, remotes and work not
/// yet committed come along. Refuses to mix it into a folder that holds files.
pub fn copy(source: &Path, target: &Path) -> Result<(), String> {
    let holds_files = std::fs::read_dir(target)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false);
    if holds_files {
        return Err(format!(
            "{} already holds files, so nothing was copied.",
            target.display()
        ));
    }
    let output = Command::new("cp")
        .args([
            "--recursive",
            "--no-target-directory",
            "--preserve=mode,timestamps",
            "--",
        ])
        .arg(source)
        .arg(target)
        .output()
        .map_err(|error| format!("cp could not be started: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}
