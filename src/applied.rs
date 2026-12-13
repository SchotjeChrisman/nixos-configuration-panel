//! The panel's entries as they were when the panel last made a system active,
//! so the Changes page can list what has changed since.

use std::io::ErrorKind;
use std::path::PathBuf;

use serde_json::Value;

use crate::changes::{Entries, OptionPath};
use crate::panel_file;

const FOLDER: &str = "nixos-configuration-panel";
const FILE: &str = "applied.json";

#[derive(Debug, PartialEq)]
pub struct Difference {
    pub option: OptionPath,
    /// `None`: the panel did not set it.
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// Before the panel has applied anything, every entry counts as a change.
pub fn load() -> Result<Entries, String> {
    let file = file();
    match std::fs::read_to_string(&file) {
        Ok(json) => {
            panel_file::parse(&json).map_err(|error| format!("{}: {error}", file.display()))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Entries::new()),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

pub fn remember(entries: &Entries) -> Result<(), String> {
    let file = file();
    let write = || -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&file, panel_file::values_text(entries))
    };
    write().map_err(|error| format!("{}: {error}", file.display()))
}

fn file() -> PathBuf {
    gtk::glib::user_data_dir().join(FOLDER).join(FILE)
}

/// In option order.
pub fn differences(applied: &Entries, now: &Entries) -> Vec<Difference> {
    let mut options: Vec<&OptionPath> = applied.keys().chain(now.keys()).collect();
    options.sort();
    options.dedup();
    options
        .into_iter()
        .filter(|option| applied.get(*option) != now.get(*option))
        .map(|option| Difference {
            option: option.clone(),
            before: applied.get(option).cloned(),
            after: now.get(option).cloned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(name: &str) -> OptionPath {
        name.split('.').map(String::from).collect()
    }

    #[test]
    fn lists_set_changed_and_removed_entries() {
        let applied = Entries::from([
            (path("services.openssh.enable"), json!(true)),
            (path("time.timeZone"), json!("UTC")),
            (path("networking.firewall.enable"), json!(true)),
        ]);
        let now = Entries::from([
            (path("services.openssh.enable"), json!(true)),
            (path("time.timeZone"), json!("Europe/Amsterdam")),
            (path("i18n.defaultLocale"), json!("nl_NL.UTF-8")),
        ]);

        assert_eq!(
            differences(&applied, &now),
            [
                Difference {
                    option: path("i18n.defaultLocale"),
                    before: None,
                    after: Some(json!("nl_NL.UTF-8")),
                },
                Difference {
                    option: path("networking.firewall.enable"),
                    before: Some(json!(true)),
                    after: None,
                },
                Difference {
                    option: path("time.timeZone"),
                    before: Some(json!("UTC")),
                    after: Some(json!("Europe/Amsterdam")),
                },
            ]
        );
    }
}
