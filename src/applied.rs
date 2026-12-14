//! The panel's entries in the system the next boot starts: the panel's loader
//! puts them in the system it builds, so every generation carries its own and
//! going back to one brings its entries back with it.

use std::io::ErrorKind;

use serde_json::Value;

use crate::changes::{Entries, OptionPath};
use crate::panel_file;

/// Where the loader puts them, through `environment.etc`.
const APPLIED_VALUES: &str =
    "/nix/var/nix/profiles/system/etc/nixos-configuration-panel/values.json";

#[derive(Debug, PartialEq)]
pub struct Difference {
    pub option: OptionPath,
    /// `None`: the panel did not set it.
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// `None` for a system the panel's loader did not build: what the panel set in it is unknown.
pub fn load() -> Result<Option<Entries>, String> {
    match std::fs::read_to_string(APPLIED_VALUES) {
        Ok(json) => panel_file::parse(&json)
            .map(Some)
            .map_err(|error| format!("{APPLIED_VALUES}: {error}")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{APPLIED_VALUES}: {error}")),
    }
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
