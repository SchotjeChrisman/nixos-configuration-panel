//! The row of one option: its label, a line of explanation, and its value, as a
//! control when the panel can change it. Pressing the row opens the option's details.

use adw::prelude::*;
use serde_json::Value;

use crate::changes::{PanelValue, Setting};
use crate::control::{Control, literal_value};
use crate::details;
use crate::label::plain_label;
use crate::list_page::list_row;
use crate::nix_dialog;
use crate::nix_text;
use crate::options::OptionInfo;
use crate::pages::Browser;
use crate::values::SetValue;

const DESCRIPTION_LINES_ON_A_ROW: i32 = 2;
const WIDEST_VALUE_IN_CHARACTERS: i32 = 24;
const TEXT_FIELD_WIDTH_IN_CHARACTERS: i32 = 20;
const SPACE_BETWEEN_SUFFIXES: i32 = 6;
/// Plain definitions, which the panel's Nix text joins for types that merge.
const PLAIN_PRIORITY: i64 = 100;

pub fn option_row(browser: &Browser, option: &OptionInfo, subtitle: &str) -> adw::ActionRow {
    if Control::for_list(&option.type_name).is_some() {
        return list_row(browser, option, subtitle);
    }
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    let row = plain_text_row(&plain_label(name), subtitle);
    let suffix = gtk::Box::new(gtk::Orientation::Horizontal, SPACE_BETWEEN_SUFFIXES);
    row.add_suffix(&suffix);
    show_value(browser, option, &suffix);
    row.set_activatable(true);
    row.connect_activated({
        let browser = browser.clone();
        let option = option.clone();
        move |row| details::present(&option, browser.values.borrow().get(&option.path), row)
    });
    row
}

/// Fills the row's end: a control, or the value as text, and the undo arrow
/// when the panel sets the option.
fn show_value(browser: &Browser, option: &OptionInfo, suffix: &gtk::Box) {
    while let Some(child) = suffix.first_child() {
        suffix.remove(&child);
    }
    let set_value = browser.values.borrow().get(&option.path).cloned();
    let undo = undo_button(browser, option, suffix);
    let current = match browser.changes.borrow().panel_value(&option.path) {
        PanelValue::Saved(Setting::Value { value })
        | PanelValue::Unsaved(Setting::Value { value }) => Some(value.clone()),
        // Only list options get additions, and they have rows of their own.
        PanelValue::Saved(Setting::Additions { .. })
        | PanelValue::Unsaved(Setting::Additions { .. }) => None,
        PanelValue::Saved(Setting::Nix { nix, .. })
        | PanelValue::Unsaved(Setting::Nix { nix, .. }) => {
            let shown = value_label(&first_line(nix));
            shown.remove_css_class("dim-label");
            suffix.append(&shown);
            if let Some(edit) = nix_button(browser, option, set_value.as_ref(), nix, suffix) {
                suffix.append(&edit);
            }
            return suffix.append(&undo);
        }
        PanelValue::Removing => {
            suffix.append(&value_label("Removed on save"));
            undo.set_tooltip_text(Some("Keep the panel's value"));
            return suffix.append(&undo);
        }
        PanelValue::None => {
            undo.set_visible(false);
            set_value
                .as_ref()
                .filter(|set_value| !set_value.could_not_be_read)
                .map(|set_value| set_value.value.clone())
                .or_else(|| option.default.as_deref().and_then(literal_value))
        }
    };
    show_current(browser, option, set_value.as_ref(), current, suffix, &undo);
}

fn show_current(
    browser: &Browser,
    option: &OptionInfo,
    set_value: Option<&SetValue>,
    current: Option<Value>,
    suffix: &gtk::Box,
    undo: &gtk::Button,
) {
    let control = editable_control(browser, option, set_value);
    let has_control = control.is_some();
    match (control, current) {
        (Some(control), Some(value)) if control.accepts(&value) => {
            suffix.append(&control_widget(browser, option, &control, &value, undo));
        }
        _ => suffix.append(&read_only_value(option, set_value)),
    }
    if !has_control && let Some(edit) = nix_button(browser, option, set_value, "", suffix) {
        suffix.append(&edit);
    }
    suffix.append(undo);
}

fn editable_control(
    browser: &Browser,
    option: &OptionInfo,
    set_value: Option<&SetValue>,
) -> Option<Control> {
    if !can_be_set(browser, option, set_value) {
        return None;
    }
    Control::for_type(&option.type_name)
}

fn can_be_set(browser: &Browser, option: &OptionInfo, set_value: Option<&SetValue>) -> bool {
    let is_forced = set_value.is_some_and(SetValue::is_forced);
    browser.can_edit.get() && !option.is_read_only && !is_forced && !names_a_template(option)
}

/// The button that sets an option without a control as Nix text.
fn nix_button(
    browser: &Browser,
    option: &OptionInfo,
    set_value: Option<&SetValue>,
    text: &str,
    suffix: &gtk::Box,
) -> Option<gtk::Button> {
    let has_control = Control::for_type(&option.type_name).is_some();
    if has_control || !can_be_set(browser, option, set_value) {
        return None;
    }
    let merges = nix_text::merges_definitions(&option.type_name);
    // Joining needs the others' priority; 1500 when only the default sets it.
    // ponytail: the reader knows it only for options set in the user's own files; for others
    // the panel joins at 100, which replaces a default. Evaluate the option's priority when that matters.
    let priority = merges.then(|| {
        set_value.map_or(PLAIN_PRIORITY, |set_value| {
            set_value.priority.max(PLAIN_PRIORITY)
        })
    });
    let explanation = if merges {
        "Joins what your files and NixOS set. pkgs, lib and config can be used."
    } else {
        "Replaces what your files set. pkgs, lib and config can be used."
    };
    let edit = gtk::Button::from_icon_name("document-edit-symbolic");
    edit.set_tooltip_text(Some("Set as Nix"));
    edit.set_valign(gtk::Align::Center);
    edit.add_css_class("flat");
    edit.connect_clicked({
        let browser = browser.clone();
        let option = option.clone();
        let suffix = suffix.clone();
        let text = text.to_string();
        move |edit| {
            let name = option.path.last().map(String::as_str).unwrap_or_default();
            let set = {
                let browser = browser.clone();
                let option = option.clone();
                let suffix = suffix.clone();
                move |nix: String| {
                    let setting = Setting::Nix { nix, priority };
                    browser.changes.borrow_mut().set(&option.path, setting);
                    show_value(&browser, &option, &suffix);
                    (browser.on_change)();
                }
            };
            nix_dialog::present(edit, &plain_label(name), &text, explanation, set);
        }
    });
    Some(edit)
}

/// `users.users.<name>.shell` stands for every user; writing it would set a user named `<name>`.
pub fn names_a_template(option: &OptionInfo) -> bool {
    option
        .path
        .iter()
        .any(|name| name == "*" || name.starts_with('<') && name.ends_with('>'))
}

fn read_only_value(option: &OptionInfo, set_value: Option<&SetValue>) -> gtk::Widget {
    let Some(set_value) = set_value else {
        let default = option
            .default
            .as_deref()
            .map(first_line)
            .unwrap_or_default();
        return value_label(&default).upcast();
    };
    let label = value_label(&set_value.shown());
    label.remove_css_class("dim-label");
    if !set_value.is_forced() {
        return label.upcast();
    }
    let forced = gtk::Box::new(gtk::Orientation::Horizontal, SPACE_BETWEEN_SUFFIXES);
    let lock = gtk::Image::from_icon_name("changes-prevent-symbolic");
    lock.set_tooltip_text(Some(&format!("Forced in {}", set_value.files.join(", "))));
    forced.append(&lock);
    forced.append(&label);
    forced.upcast()
}

fn control_widget(
    browser: &Browser,
    option: &OptionInfo,
    control: &Control,
    value: &Value,
    undo: &gtk::Button,
) -> gtk::Widget {
    let stage = {
        let browser = browser.clone();
        let path = option.path.clone();
        let undo = undo.clone();
        move |value: Value| {
            browser.changes.borrow_mut().set(&path, value.into());
            undo.set_visible(true);
            (browser.on_change)();
        }
    };
    let widget: gtk::Widget = match control {
        Control::Switch => {
            let switch = gtk::Switch::new();
            switch.set_active(value.as_bool().unwrap_or_default());
            switch.connect_active_notify(move |switch| stage(Value::Bool(switch.is_active())));
            switch.upcast()
        }
        Control::Choice { choices, .. } => {
            let names: Vec<&str> = choices.iter().map(String::as_str).collect();
            let dropdown = gtk::DropDown::from_strings(&names);
            let position = choices
                .iter()
                .position(|choice| Some(choice.as_str()) == value.as_str());
            dropdown.set_selected(position.map_or(gtk::INVALID_LIST_POSITION, |at| at as u32));
            let choices = choices.clone();
            dropdown.connect_selected_notify(move |dropdown| {
                if let Some(choice) = choices.get(dropdown.selected() as usize) {
                    stage(Value::String(choice.clone()));
                }
            });
            dropdown.upcast()
        }
        Control::Number { lowest, highest } => {
            let spin = gtk::SpinButton::with_range(*lowest as f64, *highest as f64, 1.0);
            spin.set_numeric(true);
            spin.set_value(value.as_i64().unwrap_or_default() as f64);
            spin.connect_value_changed(move |spin| stage(Value::from(spin.value() as i64)));
            spin.upcast()
        }
        Control::Text { may_be_null, .. } => {
            let entry = gtk::Entry::new();
            entry.set_width_chars(TEXT_FIELD_WIDTH_IN_CHARACTERS);
            if *may_be_null {
                entry.set_placeholder_text(Some("None"));
            }
            entry.set_text(value.as_str().unwrap_or_default());
            let control = control.clone();
            entry.connect_changed(move |entry| {
                let value = Value::String(entry.text().to_string());
                if control.accepts(&value) {
                    entry.remove_css_class("error");
                    stage(value);
                } else {
                    entry.add_css_class("error");
                }
            });
            entry.upcast()
        }
    };
    widget.set_valign(gtk::Align::Center);
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    widget.update_property(&[gtk::accessible::Property::Label(&plain_label(name))]);
    widget
}

fn undo_button(browser: &Browser, option: &OptionInfo, suffix: &gtk::Box) -> gtk::Button {
    let undo = gtk::Button::from_icon_name("edit-undo-symbolic");
    undo.set_tooltip_text(Some("Remove the panel's value"));
    undo.set_valign(gtk::Align::Center);
    undo.add_css_class("flat");
    undo.connect_clicked({
        let browser = browser.clone();
        let option = option.clone();
        let suffix = suffix.clone();
        move |_| {
            browser.changes.borrow_mut().undo(&option.path);
            show_value(&browser, &option, &suffix);
            (browser.on_change)();
        }
    });
    undo
}

/// Option names and descriptions contain `<` and `&`, which a row would
/// otherwise read as markup.
pub fn plain_text_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_subtitle_lines(DESCRIPTION_LINES_ON_A_ROW);
    row
}

pub fn value_label(value: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(value)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(WIDEST_VALUE_IN_CHARACTERS)
        .css_classes(["dim-label"])
        .build()
}

fn first_line(text: &str) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    if lines.next().is_some() {
        format!("{first} …")
    } else {
        first.to_string()
    }
}
