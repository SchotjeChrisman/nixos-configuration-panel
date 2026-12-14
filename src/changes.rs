//! What the panel sets: the entries saved in its file, and the changes made
//! since, which wait for Save.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type OptionPath = Vec<String>;
/// The panel's file, by option path.
pub type Entries = BTreeMap<OptionPath, Setting>;

/// What the panel sets one option to. In the panel's file it is
/// `"value": ...`, `"add": [...], "priority": ...` or `"nix": "..."`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Setting {
    /// Entries added to a list, at the priority the list's other definitions
    /// have, so they join them instead of replacing them.
    Additions { add: Vec<Value>, priority: i64 },
    /// Nix text, for types the panel has no control for. Without a priority it
    /// replaces hand-written values; with one it joins definitions that merge.
    Nix {
        nix: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        priority: Option<i64>,
    },
    /// A value that replaces hand-written ones.
    Value { value: Value },
}

impl From<Value> for Setting {
    fn from(value: Value) -> Setting {
        Setting::Value { value }
    }
}

/// The panel's part in one option.
#[derive(Debug, PartialEq)]
pub enum PanelValue<'a> {
    None,
    Saved(&'a Setting),
    Unsaved(&'a Setting),
    /// The saved entry goes when the changes are saved.
    Removing,
}

#[derive(Debug, Default)]
pub struct Changes {
    saved: Entries,
    /// `None` removes the saved entry.
    unsaved: BTreeMap<OptionPath, Option<Setting>>,
}

impl Changes {
    pub fn new(saved: Entries) -> Changes {
        Changes {
            saved,
            unsaved: BTreeMap::new(),
        }
    }

    pub fn set(&mut self, path: &OptionPath, setting: Setting) {
        if self.saved.get(path) == Some(&setting) {
            self.unsaved.remove(path);
        } else {
            self.unsaved.insert(path.clone(), Some(setting));
        }
    }

    /// The undo arrow: drops the panel's entry, or keeps it after all when it
    /// was already going.
    pub fn undo(&mut self, path: &OptionPath) {
        let is_removing = matches!(self.unsaved.get(path), Some(None));
        if self.saved.contains_key(path) && !is_removing {
            self.unsaved.insert(path.clone(), None);
        } else {
            self.unsaved.remove(path);
        }
    }

    pub fn panel_value(&self, path: &OptionPath) -> PanelValue<'_> {
        match (self.unsaved.get(path), self.saved.get(path)) {
            (Some(Some(setting)), _) => PanelValue::Unsaved(setting),
            (Some(None), _) => PanelValue::Removing,
            (None, Some(setting)) => PanelValue::Saved(setting),
            (None, None) => PanelValue::None,
        }
    }

    pub fn unsaved_count(&self) -> usize {
        self.unsaved.len()
    }

    /// The entries the file holds once the changes are saved.
    pub fn to_save(&self) -> Entries {
        let mut entries = self.saved.clone();
        for (path, change) in &self.unsaved {
            match change {
                Some(setting) => entries.insert(path.clone(), setting.clone()),
                None => entries.remove(path),
            };
        }
        entries
    }

    pub fn mark_saved(&mut self, entries: Entries) {
        self.saved = entries;
        self.unsaved.clear();
    }

    pub fn discard(&mut self) {
        self.unsaved.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(value: Value) -> Setting {
        value.into()
    }

    fn path(name: &str) -> OptionPath {
        name.split('.').map(String::from).collect()
    }

    fn saved_ssh() -> Changes {
        Changes::new(Entries::from([(
            path("services.openssh.enable"),
            json!(true).into(),
        )]))
    }

    #[test]
    fn a_change_waits_until_saved() {
        let mut changes = Changes::default();
        changes.set(&path("time.timeZone"), json!("Europe/Amsterdam").into());

        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::Unsaved(&value(json!("Europe/Amsterdam")))
        );
        assert_eq!(changes.unsaved_count(), 1);

        let entries = changes.to_save();
        changes.mark_saved(entries);
        assert_eq!(changes.unsaved_count(), 0);
        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::Saved(&value(json!("Europe/Amsterdam")))
        );
    }

    #[test]
    fn setting_the_saved_value_again_is_no_change() {
        let mut changes = saved_ssh();
        changes.set(&path("services.openssh.enable"), json!(false).into());
        changes.set(&path("services.openssh.enable"), json!(true).into());

        assert_eq!(changes.unsaved_count(), 0);
    }

    #[test]
    fn undo_removes_a_saved_entry_on_save_and_a_second_undo_keeps_it() {
        let mut changes = saved_ssh();
        let ssh = path("services.openssh.enable");

        changes.undo(&ssh);
        assert_eq!(changes.panel_value(&ssh), PanelValue::Removing);
        assert!(changes.to_save().is_empty());

        changes.undo(&ssh);
        assert_eq!(
            changes.panel_value(&ssh),
            PanelValue::Saved(&value(json!(true)))
        );
        assert_eq!(changes.unsaved_count(), 0);
    }

    #[test]
    fn undo_of_a_new_entry_forgets_it() {
        let mut changes = Changes::default();
        changes.set(&path("time.timeZone"), json!("UTC").into());
        changes.undo(&path("time.timeZone"));

        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::None
        );
        assert_eq!(changes.unsaved_count(), 0);
    }

    #[test]
    fn reads_and_writes_values_and_list_additions() {
        let json = r#"[{"value":null},{"add":[22,80],"priority":100},{"nix":"[ pkgs.hello ]"},{"nix":"{ }","priority":1500}]"#;
        let settings: Vec<Setting> = serde_json::from_str(json).unwrap();

        assert_eq!(
            settings,
            [
                value(Value::Null),
                Setting::Additions {
                    add: vec![json!(22), json!(80)],
                    priority: 100
                },
                Setting::Nix {
                    nix: "[ pkgs.hello ]".to_string(),
                    priority: None
                },
                Setting::Nix {
                    nix: "{ }".to_string(),
                    priority: Some(1500)
                }
            ]
        );
        assert_eq!(serde_json::to_string(&settings).unwrap(), json);
    }

    #[test]
    fn undo_of_a_changed_saved_entry_removes_it() {
        let mut changes = saved_ssh();
        let ssh = path("services.openssh.enable");
        changes.set(&ssh, json!(false).into());
        changes.undo(&ssh);

        assert_eq!(changes.panel_value(&ssh), PanelValue::Removing);
    }
}
