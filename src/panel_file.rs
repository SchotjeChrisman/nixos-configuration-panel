//! The panel's own file in the configuration folder: the values as JSON, and a
//! fixed Nix module beside it that the configuration imports and that sets them.
//! The panel writes only these two files; hand-written files are never touched.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::changes::{Entries, OptionPath, Setting};
use crate::nix_text;
use serde::{Deserialize, Serialize};

pub const FOLDER: &str = "nixos-configuration-panel";
/// Between a plain definition (100) and a forced one (50): the panel's values
/// win over hand-written ones and lose to forced ones.
pub const PRIORITY: i64 = 75;

pub struct PanelFile {
    configuration: PathBuf,
    host: String,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    option: OptionPath,
    #[serde(flatten)]
    setting: Setting,
}

impl PanelFile {
    /// The host name becomes a file name and a Nix path, so only plain names pass.
    pub fn new(configuration: &Path, host: &str) -> Result<PanelFile, String> {
        let is_plain_name = !host.is_empty()
            && !host.starts_with('.')
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if !is_plain_name {
            return Err(format!(
                "The host name {host:?} cannot be used as a file name."
            ));
        }
        Ok(PanelFile {
            configuration: configuration.to_path_buf(),
            host: host.to_string(),
        })
    }

    /// The module to import, relative to the configuration folder.
    pub fn module(&self) -> String {
        format!("{FOLDER}/{}.nix", self.host)
    }

    fn values(&self) -> String {
        format!("{FOLDER}/{}.json", self.host)
    }

    pub fn load(&self) -> Result<Entries, String> {
        let file = self.configuration.join(self.values());
        let json = match std::fs::read_to_string(&file) {
            Ok(json) => json,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Entries::new()),
            Err(error) => return Err(format!("{}: {error}", file.display())),
        };
        parse(&json).map_err(|error| format!("{}: {error}", file.display()))
    }

    /// Brings a loader written by an older panel up to date, so a build without
    /// unsaved changes still gets what this panel's loader does. A missing one
    /// is left for `save` to create.
    pub fn update_module(&self) -> Result<(), String> {
        let path = self.configuration.join(self.module());
        let current = module_text(&self.host);
        let problem = |error: std::io::Error| format!("{}: {error}", path.display());
        match std::fs::read_to_string(&path) {
            Ok(text) if text != current => write_whole(&path, &current).map_err(problem),
            Ok(_) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(problem(error)),
        }
    }

    /// Writes both files whole. Files the panel creates are made known to git,
    /// as a flake in a git folder cannot see files git does not know.
    pub fn save(&self, entries: &Entries) -> Result<(), String> {
        std::fs::create_dir_all(self.configuration.join(FOLDER))
            .map_err(|error| format!("{}: {error}", self.configuration.display()))?;
        let mut created = Vec::new();
        for (file, text) in [
            (self.values(), values_text(entries)),
            (self.module(), module_text(&self.host)),
        ] {
            let path = self.configuration.join(&file);
            if !path.exists() {
                created.push(file);
            }
            write_whole(&path, &text).map_err(|error| format!("{}: {error}", path.display()))?;
        }
        if created.is_empty() {
            Ok(())
        } else {
            intend_to_add(&self.configuration, &created)
        }
    }
}

pub fn parse(json: &str) -> Result<Entries, serde_json::Error> {
    let entries: Vec<Entry> = serde_json::from_str(json)?;
    Ok(entries
        .into_iter()
        .map(|entry| (entry.option, entry.setting))
        .collect())
}

/// Sorted by option, so a change shows as a small diff.
pub fn values_text(entries: &Entries) -> String {
    let entries: Vec<Entry> = entries
        .iter()
        .map(|(option, setting)| Entry {
            option: option.clone(),
            setting: setting.clone(),
        })
        .collect();
    let json = serde_json::to_string_pretty(&entries).expect("JSON values always serialise");
    format!("{json}\n")
}

fn module_text(host: &str) -> String {
    let head = nix_text::FUNCTION_HEAD.replace('\n', "\\n");
    format!(
        r#"# Written by the NixOS configuration panel, which rewrites this file and {host}.json whole.
# The values are in {host}.json; this module sets them above hand-written values and below forced ones.
{{ lib, pkgs, config, ... }}:
{{
  options.nixos-configuration-panel.isImported = lib.mkOption {{
    internal = true;
    default = true;
    description = "Tells the panel that the configuration imports this file.";
  }};
  config = lib.mkMerge (
    map (
      entry:
      lib.setAttrByPath entry.option (
        if entry ? add then
          lib.mkOverride entry.priority entry.add
        else if entry ? nix then
          lib.mkOverride (entry.priority or {PRIORITY}) (
            import (builtins.toFile "nixos-configuration-panel-value.nix" "{head}${{entry.nix}}\n") {{
              inherit pkgs lib config;
            }}
          )
        else
          lib.mkOverride {PRIORITY} entry.value
      )
    ) (lib.importJSON ./{host}.json)
    # The panel compares its entries with those of the system it applied last.
    ++ [ {{ environment.etc."nixos-configuration-panel/values.json".source = ./{host}.json; }} ]
  );
}}
"#
    )
}

/// Through a file beside it, so a half-written file never replaces a whole one.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    let mut unfinished = path.as_os_str().to_owned();
    unfinished.push(".new");
    std::fs::write(&unfinished, text)?;
    std::fs::rename(&unfinished, path)
}

fn intend_to_add(folder: &Path, files: &[String]) -> Result<(), String> {
    let inside_git = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output();
    let inside_git = match inside_git {
        Ok(output) => output.status.success(),
        Err(error) if error.kind() == ErrorKind::NotFound && !folder.join(".git").exists() => false,
        Err(error) => return Err(format!("git could not be started: {error}")),
    };
    if !inside_git {
        return Ok(());
    }
    let added = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["add", "--intent-to-add", "--"])
        .args(files)
        .output()
        .map_err(|error| format!("git could not be started: {error}"))?;
    if added.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git add --intent-to-add failed: {}",
            String::from_utf8_lossy(&added.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(name: &str) -> OptionPath {
        name.split('.').map(String::from).collect()
    }

    #[test]
    fn values_read_back_as_written() {
        let entries = Entries::from([
            (path("time.timeZone"), json!("Europe/Amsterdam").into()),
            (path("services.openssh.enable"), json!(true).into()),
            (
                path("services.openssh.settings.PermitRootLogin"),
                json!("say \"no\" ${x}").into(),
            ),
            (
                path("networking.firewall.allowedTCPPorts"),
                Setting::Additions {
                    add: vec![json!(22), json!(8080)],
                    priority: 100,
                },
            ),
        ]);

        assert_eq!(parse(&values_text(&entries)).unwrap(), entries);
    }

    #[test]
    fn module_reads_the_values_of_its_own_host() {
        let text = module_text("chris-laptop");

        assert!(text.contains("lib.importJSON ./chris-laptop.json"));
        assert!(text.contains("lib.mkOverride 75 entry.value"));
        assert!(text.contains(r#""{ pkgs, lib, config, ... }:\n${entry.nix}\n""#));
    }

    #[test]
    fn refuses_host_names_that_are_not_plain_file_names() {
        let folder = Path::new("/srv/nixos");
        assert!(PanelFile::new(folder, "chris-laptop").is_ok());
        for host in ["", "..", "a/b", "a b", "x\"y", ".hidden", "a${b}"] {
            assert!(PanelFile::new(folder, host).is_err(), "{host:?}");
        }
    }

    #[test]
    fn saves_and_loads_in_a_folder_without_git() {
        let folder = std::env::temp_dir().join(format!("panel-file-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = PanelFile::new(&folder, "test").unwrap();
        let entries = Entries::from([(path("networking.hostName"), json!("test").into())]);

        assert_eq!(file.load().unwrap(), Entries::new());
        file.save(&entries).unwrap();
        assert_eq!(file.load().unwrap(), entries);
        assert!(folder.join("nixos-configuration-panel/test.nix").exists());

        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn brings_an_older_module_up_to_date_and_creates_none() {
        let folder = std::env::temp_dir().join(format!("panel-module-test-{}", std::process::id()));
        let module = folder.join("nixos-configuration-panel/test.nix");
        let file = PanelFile::new(&folder, "test").unwrap();

        file.update_module().unwrap();
        assert!(!module.exists());

        std::fs::create_dir_all(module.parent().unwrap()).unwrap();
        std::fs::write(&module, "# an older loader\n").unwrap();
        file.update_module().unwrap();
        assert_eq!(
            std::fs::read_to_string(&module).unwrap(),
            module_text("test")
        );

        std::fs::remove_dir_all(&folder).unwrap();
    }
}
