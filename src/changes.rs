//! What the panel sets: the entries saved in its file, and the changes made
//! since, which wait for Save.

use std::collections::BTreeMap;

use serde_json::Value;

pub type OptionPath = Vec<String>;
/// The panel's file, by option path.
pub type Entries = BTreeMap<OptionPath, Value>;

/// The panel's part in one option.
#[derive(Debug, PartialEq)]
pub enum PanelValue<'a> {
    None,
    Saved(&'a Value),
    Unsaved(&'a Value),
    /// The saved entry goes when the changes are saved.
    Removing,
}

#[derive(Debug, Default)]
pub struct Changes {
    saved: Entries,
    /// `None` removes the saved entry.
    unsaved: BTreeMap<OptionPath, Option<Value>>,
}

impl Changes {
    pub fn new(saved: Entries) -> Changes {
        Changes {
            saved,
            unsaved: BTreeMap::new(),
        }
    }

    pub fn set(&mut self, path: &OptionPath, value: Value) {
        if self.saved.get(path) == Some(&value) {
            self.unsaved.remove(path);
        } else {
            self.unsaved.insert(path.clone(), Some(value));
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
            (Some(Some(value)), _) => PanelValue::Unsaved(value),
            (Some(None), _) => PanelValue::Removing,
            (None, Some(value)) => PanelValue::Saved(value),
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
                Some(value) => entries.insert(path.clone(), value.clone()),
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

    fn path(name: &str) -> OptionPath {
        name.split('.').map(String::from).collect()
    }

    fn saved_ssh() -> Changes {
        Changes::new(Entries::from([(
            path("services.openssh.enable"),
            json!(true),
        )]))
    }

    #[test]
    fn a_change_waits_until_saved() {
        let mut changes = Changes::default();
        changes.set(&path("time.timeZone"), json!("Europe/Amsterdam"));

        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::Unsaved(&json!("Europe/Amsterdam"))
        );
        assert_eq!(changes.unsaved_count(), 1);

        let entries = changes.to_save();
        changes.mark_saved(entries);
        assert_eq!(changes.unsaved_count(), 0);
        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::Saved(&json!("Europe/Amsterdam"))
        );
    }

    #[test]
    fn setting_the_saved_value_again_is_no_change() {
        let mut changes = saved_ssh();
        changes.set(&path("services.openssh.enable"), json!(false));
        changes.set(&path("services.openssh.enable"), json!(true));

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
        assert_eq!(changes.panel_value(&ssh), PanelValue::Saved(&json!(true)));
        assert_eq!(changes.unsaved_count(), 0);
    }

    #[test]
    fn undo_of_a_new_entry_forgets_it() {
        let mut changes = Changes::default();
        changes.set(&path("time.timeZone"), json!("UTC"));
        changes.undo(&path("time.timeZone"));

        assert_eq!(
            changes.panel_value(&path("time.timeZone")),
            PanelValue::None
        );
        assert_eq!(changes.unsaved_count(), 0);
    }

    #[test]
    fn undo_of_a_changed_saved_entry_removes_it() {
        let mut changes = saved_ssh();
        let ssh = path("services.openssh.enable");
        changes.set(&ssh, json!(false));
        changes.undo(&ssh);

        assert_eq!(changes.panel_value(&ssh), PanelValue::Removing);
    }
}
