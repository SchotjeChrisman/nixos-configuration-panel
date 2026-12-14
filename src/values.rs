//! The values a configuration's own files give to options, read by evaluating
//! the configuration with Nix, and kept between runs so they show at once.

use std::collections::HashMap;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use serde_json::Value;

use crate::configuration::Configuration;
use crate::panel_file;

const READER: &str = include_str!("../data/values.nix");
/// Each option that aborts the evaluation costs one more evaluation.
const MOST_ATTEMPTS: usize = 20;
/// The context line `data/values.nix` puts around each option it reads.
const ABORT_CONTEXT_START: &str = "… while reading option ";
const ABORT_CONTEXT_END: &str = " for the panel";
const CACHE_FOLDER: &str = "nixos-configuration-panel";
const CACHE_FILE: &str = "values.json";

#[derive(Clone, Debug, PartialEq)]
pub struct SetValue {
    pub value: Value,
    pub could_not_be_read: bool,
    /// Relative to the configuration's folder.
    pub files: Vec<String>,
    /// Of the definitions that count; lower wins.
    pub priority: i64,
    /// A list's definitions that count, each with its file. Empty for other types.
    pub definitions: Vec<Definition>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Definition {
    /// Relative to the configuration's folder for its own files, else a store path.
    pub file: String,
    pub value: Value,
}

impl Definition {
    /// `services/networking/ssh/sshd.nix` for a NixOS module in the store.
    pub fn file_label(&self) -> String {
        match self.file.split_once("/nixos/modules/") {
            Some((store_path, module)) if store_path.starts_with("/nix/store/") => {
                format!("NixOS: {module}")
            }
            _ => self.file.clone(),
        }
    }

    /// Whether the panel's own module made it.
    pub fn is_the_panels(&self) -> bool {
        self.file.starts_with(&format!("{}/", panel_file::FOLDER))
    }
}

impl SetValue {
    /// The value as a row shows it.
    pub fn shown(&self) -> String {
        if self.could_not_be_read {
            "Could not be read".to_string()
        } else {
            display(&self.value)
        }
    }

    /// Set at a priority the panel's own values cannot beat (`lib.mkForce`).
    pub fn is_forced(&self) -> bool {
        self.priority < panel_file::PRIORITY
    }
}

/// Keyed by option path.
pub type Values = HashMap<Vec<String>, SetValue>;

/// What one evaluation of the configuration told.
#[derive(Debug, Default)]
pub struct Reading {
    pub values: Values,
    /// Whether the configuration imports the module the panel writes.
    pub is_imported: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReading {
    is_imported: bool,
    values: Vec<RawEntry>,
}

#[derive(Deserialize)]
struct RawEntry {
    loc: Vec<String>,
    value: Value,
    failed: bool,
    files: Vec<String>,
    priority: i64,
    #[serde(default)]
    definitions: Vec<Definition>,
}

pub fn parse(json: &str) -> Result<Reading, serde_json::Error> {
    let reading: RawReading = serde_json::from_str(json)?;
    let values = reading
        .values
        .into_iter()
        .map(|entry| {
            let value = SetValue {
                value: entry.value,
                could_not_be_read: entry.failed,
                files: entry.files,
                priority: entry.priority,
                definitions: entry.definitions,
            };
            (entry.loc, value)
        })
        .collect();
    Ok(Reading {
        values,
        is_imported: reading.is_imported,
    })
}

/// Evaluates the configuration and returns the values as JSON. Takes seconds,
/// so it runs off the main thread.
pub fn read(configuration: &Configuration) -> Result<String, String> {
    let mut skipped: Vec<String> = Vec::new();
    for _ in 0..MOST_ATTEMPTS {
        let output = evaluate(configuration, &skipped)?;
        if output.status.success() {
            return String::from_utf8(output.stdout).map_err(|error| error.to_string());
        }
        let errors = String::from_utf8_lossy(&output.stderr);
        match option_that_aborted(&errors) {
            Some(option) if !skipped.contains(&option) => skipped.push(option),
            _ => return Err(last_error(&errors)),
        }
    }
    Err(format!(
        "{MOST_ATTEMPTS} options could not be evaluated, so the panel stopped reading."
    ))
}

fn evaluate(
    configuration: &Configuration,
    skipped: &[String],
) -> Result<std::process::Output, String> {
    let skipped = serde_json::to_string(skipped).map_err(|error| error.to_string())?;
    Command::new("nix-instantiate")
        .args(["--extra-experimental-features", "nix-command flakes"])
        .args(["--eval", "--strict", "--json", "--show-trace"])
        .args(["--expr", READER])
        .args(["--argstr", "configuration"])
        .arg(&configuration.folder)
        .args(["--argstr", "host", &configuration.host])
        .args(["--argstr", "skip", &skipped])
        .output()
        .map_err(|error| format!("nix-instantiate could not be started: {error}"))
}

/// The option whose reading aborted, from Nix's trace. The abort itself often
/// names another option, one this option's definitions depend on.
fn option_that_aborted(errors: &str) -> Option<String> {
    errors.lines().find_map(|line| {
        let option = line
            .trim_start()
            .strip_prefix(ABORT_CONTEXT_START)?
            .strip_suffix(ABORT_CONTEXT_END)?;
        Some(option.to_string())
    })
}

fn last_error(errors: &str) -> String {
    errors
        .lines()
        .rev()
        .find_map(|line| line.trim_start().strip_prefix("error:"))
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .unwrap_or("Nix could not evaluate the configuration.")
        .to_string()
}

pub fn display(value: &Value) -> String {
    match value {
        Value::Bool(true) => "On".to_string(),
        Value::Bool(false) => "Off".to_string(),
        Value::Null => "None".to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) if items.is_empty() => "None".to_string(),
        Value::Array(items) => items.iter().map(display).collect::<Vec<_>>().join(", "),
        other => other.to_string(),
    }
}

pub fn cached() -> Option<Reading> {
    let json = match std::fs::read_to_string(cache_file()) {
        Ok(json) => json,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            eprintln!("{}: {error}", cache_file().display());
            return None;
        }
    };
    // A damaged cache only costs the wait for a fresh read.
    parse(&json)
        .inspect_err(|error| eprintln!("{}: {error}", cache_file().display()))
        .ok()
}

/// Kept readable by the user alone: a configuration may hold values meant to stay private.
pub fn remember(json: &str) -> std::io::Result<()> {
    let file = cache_file();
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(file)?
        .write_all(json.as_bytes())
}

fn cache_file() -> PathBuf {
    gtk::glib::user_cache_dir()
        .join(CACHE_FOLDER)
        .join(CACHE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = r#"error:
       … while calling anonymous lambda
         at «string»:66:8:
           66|     && builtins.addErrorContext "while reading option ${name} for the panel" (ownFiles option != [ ]);
       … while reading option hardware.nvidia.gsp.enable for the panel

       … while evaluating the option `hardware.nvidia.open':

       error: expected a set but found null: null"#;

    #[test]
    fn finds_the_option_being_read_not_the_one_it_depends_on() {
        assert_eq!(
            option_that_aborted(TRACE).as_deref(),
            Some("hardware.nvidia.gsp.enable")
        );
    }

    #[test]
    fn finds_no_option_when_the_configuration_itself_fails() {
        assert_eq!(
            option_that_aborted("error: getting status of '/srv/nixos': No such file"),
            None
        );
    }

    #[test]
    fn reports_the_last_error_message() {
        assert_eq!(last_error(TRACE), "expected a set but found null: null");
    }

    #[test]
    fn parses_values_by_option_path() {
        let reading = parse(
            r#"{"isImported":true,"values":[{"loc":["services","openssh","enable"],"value":true,"failed":false,"files":["configuration.nix"],"priority":50}]}"#,
        )
        .unwrap();
        let path: Vec<String> = ["services", "openssh", "enable"].map(String::from).into();
        let value = &reading.values[&path];
        assert!(reading.is_imported);
        assert_eq!(value.value, Value::Bool(true));
        assert_eq!(value.files, ["configuration.nix"]);
        assert!(value.is_forced());
    }

    #[test]
    fn displays_values_plainly() {
        assert_eq!(display(&serde_json::json!(true)), "On");
        assert_eq!(display(&serde_json::json!([22, 80])), "22, 80");
        assert_eq!(display(&serde_json::json!([])), "None");
        assert_eq!(
            display(&serde_json::json!("Europe/Amsterdam")),
            "Europe/Amsterdam"
        );
    }
}
