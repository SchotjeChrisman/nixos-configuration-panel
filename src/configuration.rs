//! Where the configuration the panel reads and changes is: the panel's own
//! folder, which its NixOS module names, for this machine's host name. As with
//! nixos-rebuild, a `flake.nix` that is a symlink leads to the folder it points into.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Written by the panel's NixOS module.
const LOCATION_FILE: &str = "/etc/nixos-configuration-panel/configuration";
const DEFAULT_FOLDER: &str = "/var/lib/nixos-configuration-panel";

#[derive(Clone)]
pub struct Configuration {
    pub folder: PathBuf,
    pub host: String,
}

pub fn find() -> Result<Configuration, String> {
    let folder = match std::fs::read_to_string(LOCATION_FILE) {
        Ok(text) if !text.trim().is_empty() => text.trim().trim_end_matches('/').to_string(),
        Ok(_) => DEFAULT_FOLDER.to_string(),
        Err(error) if error.kind() == ErrorKind::NotFound => DEFAULT_FOLDER.to_string(),
        Err(error) => return Err(format!("{LOCATION_FILE}: {error}")),
    };
    Ok(Configuration {
        folder: flake_folder(Path::new(&folder)),
        host: gtk::glib::host_name().to_string(),
    })
}

/// `flake.nix` may be a symlink into the real flake, which is what nixos-rebuild builds.
pub fn flake_folder(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder.join("flake.nix"))
        .ok()
        .and_then(|flake| flake.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| folder.to_path_buf())
}
