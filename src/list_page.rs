//! The row and the page of a list option: entries from elsewhere are locked
//! and name their file, the panel's own entries can be removed, and a row at
//! the end adds one.

use std::rc::Rc;

use adw::prelude::*;
use serde_json::Value;

use crate::control::Control;
use crate::details;
use crate::label::{first_sentence, plain_label};
use crate::list_entries::ListEntries;
use crate::option_row::{names_a_template, plain_text_row, value_label};
use crate::options::OptionInfo;
use crate::pages::{self, Browser};
use crate::values::display;

const ADDED_LABEL: &str = "Added in the panel";
const TEXT_FIELD_WIDTH_IN_CHARACTERS: i32 = 20;

/// A row that shows how many entries the list has and opens its page.
pub fn list_row(browser: &Browser, option: &OptionInfo, subtitle: &str) -> adw::ActionRow {
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    let row = plain_text_row(&plain_label(name), subtitle);
    let entries = entries_of(browser, option);
    let count = entries.from_elsewhere.len() + entries.added.len();
    row.add_suffix(&value_label(&match count {
        0 => "None".to_string(),
        1 => "1 entry".to_string(),
        _ => format!("{count} entries"),
    }));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    row.connect_activated({
        let browser = browser.clone();
        let option = option.clone();
        move |_| open(&browser, &option)
    });
    row
}

fn entries_of(browser: &Browser, option: &OptionInfo) -> ListEntries {
    let values = browser.values.borrow();
    let changes = browser.changes.borrow();
    ListEntries::new(
        option.default.as_deref(),
        values.get(&option.path),
        changes.panel_value(&option.path),
    )
}

fn open(browser: &Browser, option: &OptionInfo) {
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    let title = plain_label(name);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(&title, &option.path.join("."))));
    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&header);
    let page = adw::NavigationPage::new(&layout, &title);
    // The row that opened this page counts the entries, so it is made anew.
    page.connect_hidden({
        let browser = browser.clone();
        move |_| pages::show_new_values(&browser)
    });
    let list = Rc::new(ListPage {
        browser: browser.clone(),
        option: option.clone(),
        layout,
    });
    list.show();
    browser.navigation.push(&page);
}

struct ListPage {
    browser: Browser,
    option: OptionInfo,
    layout: adw::ToolbarView,
}

impl ListPage {
    fn show(self: &Rc<Self>) {
        let entries = entries_of(&self.browser, &self.option);
        let can_edit = self.browser.can_edit.get()
            && !self.option.is_read_only
            && !names_a_template(&self.option)
            && !entries.is_forced;

        let group = adw::PreferencesGroup::new();
        group.set_title("Entries");
        group.set_description(Some(&first_sentence(&self.option.description)));
        if entries.from_elsewhere.is_empty() && entries.added.is_empty() {
            group.add(&plain_text_row("None", ""));
        }
        for (entry, file) in &entries.from_elsewhere {
            let row = plain_text_row(&display(entry), file);
            let lock = gtk::Image::from_icon_name("changes-prevent-symbolic");
            lock.set_tooltip_text(Some("Set elsewhere; change it there"));
            row.add_prefix(&lock);
            group.add(&row);
        }
        for (position, entry) in entries.added.iter().enumerate() {
            let row = plain_text_row(&display(entry), ADDED_LABEL);
            if can_edit {
                row.add_suffix(&self.remove_button(&entries, position));
            }
            group.add(&row);
        }
        if can_edit
            && entries.can_add()
            && let Some(control) = Control::for_list(&self.option.type_name)
        {
            group.add(&self.add_row(&entries, control));
        }

        let about = adw::PreferencesGroup::new();
        let details_row = plain_text_row(
            "About this option",
            "Type, default and where it is declared",
        );
        details_row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        details_row.set_activatable(true);
        details_row.connect_activated({
            let browser = self.browser.clone();
            let option = self.option.clone();
            move |row| details::present(&option, browser.values.borrow().get(&option.path), row)
        });
        about.add(&details_row);

        let page = adw::PreferencesPage::new();
        page.add(&group);
        if entries.is_forced {
            group.set_description(Some(
                "Forced elsewhere (lib.mkForce), so the panel cannot add to it.",
            ));
        }
        page.add(&about);
        self.layout.set_content(Some(&page));
    }

    fn remove_button(self: &Rc<Self>, entries: &ListEntries, position: usize) -> gtk::Button {
        let remove = gtk::Button::from_icon_name("list-remove-symbolic");
        remove.set_tooltip_text(Some("Remove"));
        remove.set_valign(gtk::Align::Center);
        remove.add_css_class("flat");
        let setting = entries.removing(position);
        remove.connect_clicked({
            let list = self.clone();
            move |_| {
                let path = &list.option.path;
                match &setting {
                    Some(setting) => list.browser.changes.borrow_mut().set(path, setting.clone()),
                    None => list.browser.changes.borrow_mut().undo(path),
                }
                list.changed();
            }
        });
        remove
    }

    fn add_row(self: &Rc<Self>, entries: &ListEntries, control: Control) -> adw::ActionRow {
        let row = plain_text_row("Add an entry", "");
        let (editor, read_entry) = entry_editor(&control);
        let add = gtk::Button::from_icon_name("list-add-symbolic");
        add.set_tooltip_text(Some("Add"));
        add.set_valign(gtk::Align::Center);
        add.add_css_class("flat");
        row.add_suffix(&editor);
        row.add_suffix(&add);
        let add_entry = Rc::new({
            let list = self.clone();
            let editor = editor.clone();
            let entries = entries.clone();
            move || {
                let Some(entry) = read_entry() else {
                    editor.add_css_class("error");
                    return;
                };
                let setting = entries.adding(entry);
                list.browser
                    .changes
                    .borrow_mut()
                    .set(&list.option.path, setting);
                list.changed();
            }
        });
        add.connect_clicked({
            let add_entry = add_entry.clone();
            move |_| add_entry()
        });
        if let Some(text) = editor.downcast_ref::<gtk::Entry>() {
            text.connect_activate(move |_| add_entry());
        }
        row
    }

    fn changed(self: &Rc<Self>) {
        (self.browser.on_change)();
        self.show();
    }
}

/// A field for one new entry, and a way to read what it holds when valid.
fn entry_editor(control: &Control) -> (gtk::Widget, Box<dyn Fn() -> Option<Value>>) {
    let widget: gtk::Widget;
    let read: Box<dyn Fn() -> Option<Value>> = match control {
        Control::Switch => {
            let switch = gtk::Switch::new();
            widget = switch.clone().upcast();
            Box::new(move || Some(Value::Bool(switch.is_active())))
        }
        Control::Choice { choices, .. } => {
            let names: Vec<&str> = choices.iter().map(String::as_str).collect();
            let dropdown = gtk::DropDown::from_strings(&names);
            widget = dropdown.clone().upcast();
            let choices = choices.clone();
            Box::new(move || {
                choices
                    .get(dropdown.selected() as usize)
                    .cloned()
                    .map(Value::String)
            })
        }
        Control::Number { lowest, highest } => {
            let spin = gtk::SpinButton::with_range(*lowest as f64, *highest as f64, 1.0);
            spin.set_numeric(true);
            widget = spin.clone().upcast();
            Box::new(move || Some(Value::from(spin.value() as i64)))
        }
        Control::Text { .. } => {
            let entry = gtk::Entry::new();
            entry.set_width_chars(TEXT_FIELD_WIDTH_IN_CHARACTERS);
            widget = entry.clone().upcast();
            let control = control.clone();
            Box::new(move || {
                let value = Value::String(entry.text().to_string());
                (control.accepts(&value) && entry.text_length() > 0).then_some(value)
            })
        }
    };
    widget.set_valign(gtk::Align::Center);
    widget.update_property(&[gtk::accessible::Property::Label("New entry")]);
    (widget, read)
}
