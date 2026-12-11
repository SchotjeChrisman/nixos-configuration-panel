//! The dialog with everything the option list says about one option.

use adw::prelude::*;

use crate::label::{plain_label, plain_text};
use crate::options::OptionInfo;
use crate::values::SetValue;

const DIALOG_WIDTH: i32 = 480;
const DIALOG_HEIGHT: i32 = 560;

pub fn present(option: &OptionInfo, set_value: Option<&SetValue>, parent: &impl IsA<gtk::Widget>) {
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    let page = adw::PreferencesPage::new();

    let description = plain_text(&option.description);
    if !description.is_empty() {
        let explanation = adw::PreferencesGroup::new();
        explanation.add(&paragraphs(&description));
        page.add(&explanation);
    }

    if let Some(set_value) = set_value {
        let in_configuration = adw::PreferencesGroup::new();
        in_configuration.set_title("In your configuration");
        in_configuration.add(&fact_row("Value", &set_value.shown()));
        in_configuration.add(&fact_row("Set in", &set_value.files.join("\n")));
        page.add(&in_configuration);
    }

    let facts = adw::PreferencesGroup::new();
    facts.set_title("About this option");
    facts.add(&fact_row("Name", &option.path.join(".")));
    facts.add(&fact_row("Type", &option.type_name));
    if let Some(default) = &option.default {
        facts.add(&fact_row("Default", default));
    }
    if let Some(example) = &option.example {
        facts.add(&fact_row("Example", example));
    }
    if !option.declared_in.is_empty() {
        facts.add(&fact_row("Declared in", &option.declared_in.join("\n")));
    }
    if option.is_read_only {
        facts.add(&fact_row("Read-only", "NixOS sets this itself."));
    }
    page.add(&facts);

    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&adw::HeaderBar::new());
    layout.set_content(Some(&page));

    let dialog = adw::Dialog::new();
    dialog.set_title(&plain_label(name));
    dialog.set_content_width(DIALOG_WIDTH);
    dialog.set_content_height(DIALOG_HEIGHT);
    dialog.set_child(Some(&layout));
    dialog.present(Some(parent));
}

fn paragraphs(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .build()
}

/// A row in libadwaita's "property" style: a small name above its value.
fn fact_row(name: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(name);
    row.set_subtitle(value);
    row.set_subtitle_selectable(true);
    row.add_css_class("property");
    row
}
