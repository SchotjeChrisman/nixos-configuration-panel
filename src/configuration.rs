//! Where the system's configuration is, by nixos-rebuild's rule: the flake that
//! `/etc/nixos/flake.nix` points to, else `/etc/nixos/configuration.nix`, for
//! this machine's host name. The panel's NixOS module can name another folder.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Written by the panel's NixOS module when it names the folder.
const LOCATION_FILE: &str = "/etc/nixos-configuration-panel/configuration";
const DEFAULT_FOLDER: &str = "/etc/nixos";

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
fn flake_folder(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder.join("flake.nix"))
        .ok()
        .and_then(|flake| flake.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| folder.to_path_buf())
}
