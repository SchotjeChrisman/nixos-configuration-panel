//! What a list option holds, entry by entry, and what the panel writes when an
//! entry is added or removed. The module system keeps only the definitions at
//! the winning priority, so the panel adds its entries at that same priority.

use serde_json::Value;

use crate::changes::{PanelValue, Setting};
use crate::control::literal_list;
use crate::values::SetValue;

/// Plain definitions; what the panel writes when nothing else decides.
const PLAIN_PRIORITY: i64 = 100;
/// `lib.mkOptionDefault`, the priority of an option's own default.
const OPTION_DEFAULT_PRIORITY: i64 = 1500;
const DEFAULT_LABEL: &str = "Default";

#[derive(Clone, Debug, PartialEq)]
pub struct ListEntries {
    /// Entries from other files or from the default, with where they come from.
    pub from_elsewhere: Vec<(Value, String)>,
    /// Entries the panel adds.
    pub added: Vec<Value>,
    /// The priority the panel's entries are written at.
    pub priority: i64,
    /// Set at a priority the panel's entries cannot join (`lib.mkForce`).
    pub is_forced: bool,
    /// The default entries the panel copies into its own on the first addition,
    /// because its entries replace the default. `None` when the default cannot
    /// be read, so adding would lose it.
    defaults_to_keep: Option<Vec<Value>>,
}

impl ListEntries {
    pub fn new(
        default: Option<&str>,
        set_value: Option<&SetValue>,
        panel_value: PanelValue,
    ) -> ListEntries {
        let saved_priority = match &panel_value {
            PanelValue::Saved(Setting::Additions { priority, .. })
            | PanelValue::Unsaved(Setting::Additions { priority, .. }) => Some(*priority),
            _ => None,
        };
        let added = match panel_value {
            PanelValue::Saved(Setting::Additions { add, .. })
            | PanelValue::Unsaved(Setting::Additions { add, .. }) => add.clone(),
            _ => Vec::new(),
        };
        let priority = saved_priority.unwrap_or(PLAIN_PRIORITY);
        let winning = set_value.map(|set_value| set_value.priority);
        let Some(winning) = winning.filter(|winning| *winning < OPTION_DEFAULT_PRIORITY) else {
            // Only the default decides, until the panel's own entries replace it.
            let defaults = match set_value {
                Some(set_value) if !set_value.could_not_be_read => {
                    set_value.value.as_array().cloned()
                }
                Some(_) => None,
                None => default.map_or(Some(Vec::new()), literal_list),
            };
            let from_elsewhere = if added.is_empty() {
                labelled(defaults.clone().unwrap_or_default(), DEFAULT_LABEL)
            } else {
                Vec::new()
            };
            return ListEntries {
                from_elsewhere,
                added,
                priority,
                is_forced: false,
                defaults_to_keep: defaults,
            };
        };
        let from_elsewhere = set_value
            .into_iter()
            .flat_map(|set_value| &set_value.definitions)
            .filter(|definition| !definition.is_the_panels())
            .flat_map(|definition| {
                let entries = definition.value.as_array().cloned().unwrap_or_default();
                labelled(entries, &definition.file_label())
            })
            .collect();
        ListEntries {
            from_elsewhere,
            added,
            priority: saved_priority.unwrap_or(winning.max(PLAIN_PRIORITY)),
            is_forced: winning < PLAIN_PRIORITY,
            defaults_to_keep: Some(Vec::new()),
        }
    }

    /// Whether an entry can be added without losing the list's default.
    pub fn can_add(&self) -> bool {
        !self.is_forced && (!self.added.is_empty() || self.defaults_to_keep.is_some())
    }

    /// What the panel writes after adding `entry`.
    pub fn adding(&self, entry: Value) -> Setting {
        let mut add = if self.added.is_empty() {
            self.defaults_to_keep.clone().unwrap_or_default()
        } else {
            self.added.clone()
        };
        add.push(entry);
        Setting::Additions {
            add,
            priority: self.priority,
        }
    }

    /// What the panel writes after removing its entry at `position`; `None`
    /// when no entry of its own is left.
    pub fn removing(&self, position: usize) -> Option<Setting> {
        let mut add = self.added.clone();
        if position < add.len() {
            add.remove(position);
        }
        (!add.is_empty()).then_some(Setting::Additions {
            add,
            priority: self.priority,
        })
    }
}

fn labelled(entries: Vec<Value>, label: &str) -> Vec<(Value, String)> {
    entries
        .into_iter()
        .map(|entry| (entry, label.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::Definition;
    use serde_json::json;

    fn set_value(priority: i64, definitions: &[(&str, Value)]) -> SetValue {
        SetValue {
            value: Value::Null,
            could_not_be_read: false,
            files: Vec::new(),
            priority,
            definitions: definitions
                .iter()
                .map(|(file, value)| Definition {
                    file: file.to_string(),
                    value: value.clone(),
                })
                .collect(),
        }
    }

    #[test]
    fn copies_the_default_on_the_first_addition() {
        let entries = ListEntries::new(Some("[\n  22\n]"), None, PanelValue::None);

        assert_eq!(entries.from_elsewhere, [(json!(22), "Default".to_string())]);
        assert_eq!(
            entries.adding(json!(2222)),
            Setting::Additions {
                add: vec![json!(22), json!(2222)],
                priority: 100
            }
        );
    }

    #[test]
    fn copies_a_default_the_reader_evaluated() {
        let mut default_only = set_value(
            1500,
            &[("/nix/store/abc-source/nixos/modules/a.nix", json!([22]))],
        );
        default_only.value = json!([22]);
        let entries = ListEntries::new(Some("[\n  22\n]"), Some(&default_only), PanelValue::None);

        assert_eq!(entries.from_elsewhere, [(json!(22), "Default".to_string())]);
        assert_eq!(
            entries.adding(json!(2222)),
            Setting::Additions {
                add: vec![json!(22), json!(2222)],
                priority: 100
            }
        );
    }

    #[test]
    fn does_not_add_over_a_default_it_cannot_read() {
        let entries = ListEntries::new(Some("[ pkgs.vim ]"), None, PanelValue::None);

        assert!(!entries.can_add());
    }

    #[test]
    fn joins_the_hand_written_entries_at_their_priority() {
        let hand_written = set_value(
            1000,
            &[
                ("configuration.nix", json!([80])),
                (
                    "/nix/store/abc-source/nixos/modules/services/networking/ssh/sshd.nix",
                    json!([22]),
                ),
            ],
        );
        let entries = ListEntries::new(Some("[ ]"), Some(&hand_written), PanelValue::None);

        assert_eq!(
            entries.from_elsewhere,
            [
                (json!(80), "configuration.nix".to_string()),
                (
                    json!(22),
                    "NixOS: services/networking/ssh/sshd.nix".to_string()
                ),
            ]
        );
        assert_eq!(
            entries.adding(json!(443)),
            Setting::Additions {
                add: vec![json!(443)],
                priority: 1000
            }
        );
    }

    #[test]
    fn leaves_its_own_definition_out_of_the_others() {
        let saved = Setting::Additions {
            add: vec![json!(8080)],
            priority: 100,
        };
        let read = set_value(
            100,
            &[
                ("configuration.nix", json!([80])),
                ("nixos-configuration-panel/laptop.nix", json!([8080])),
            ],
        );
        let entries = ListEntries::new(Some("[ ]"), Some(&read), PanelValue::Saved(&saved));

        assert_eq!(
            entries.from_elsewhere,
            [(json!(80), "configuration.nix".to_string())]
        );
        assert_eq!(entries.added, [json!(8080)]);
        assert_eq!(entries.removing(0), None);
    }

    #[test]
    fn a_forced_list_takes_no_entries() {
        let forced = set_value(50, &[("hardening.nix", json!(["a"]))]);
        let entries = ListEntries::new(None, Some(&forced), PanelValue::None);

        assert!(entries.is_forced);
        assert!(!entries.can_add());
    }
}
