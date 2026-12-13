//! Shared by the Changes and Generations pages: what another system would
//! change, and making it active.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;

use crate::activate::{self, Action, Outcome};
use crate::panel::{Panel, show_problem};
use crate::system_diff::SystemDiff;

/// A section for packages, one for services, and a note when a restart is needed.
pub fn diff_groups(diff: &SystemDiff) -> Vec<adw::PreferencesGroup> {
    let mut groups = Vec::new();
    if diff.needs_restart {
        let restart = adw::PreferencesGroup::new();
        let row = adw::ActionRow::builder()
            .title("Restart needed")
            .subtitle("The kernel or the start-up files change; they take effect at the next boot.")
            .build();
        row.add_prefix(&gtk::Image::from_icon_name("system-reboot-symbolic"));
        restart.add(&row);
        groups.push(restart);
    }

    let services = adw::PreferencesGroup::new();
    services.set_title("Services");
    let changes = &diff.services;
    for (title, names) in [
        ("Started", &changes.added),
        ("Stopped", &changes.removed),
        ("Restarted or reloaded", &changes.changed),
    ] {
        if !names.is_empty() {
            services.add(&listing_row(title, names));
        }
    }
    if changes.added.is_empty() && changes.removed.is_empty() && changes.changed.is_empty() {
        services.add(&plain_row("No service changes"));
    }
    groups.push(services);

    let packages = adw::PreferencesGroup::new();
    packages.set_title("Packages");
    if diff.packages.is_empty() {
        packages.add(&plain_row("No package changes"));
    } else {
        packages.add(&listing_row(
            &format!("{} packages change", diff.packages.len()),
            &diff.packages,
        ));
    }
    groups.push(packages);
    groups
}

fn listing_row(title: &str, lines: &[String]) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::builder()
        .title(title)
        .subtitle(lines.len().to_string())
        .use_markup(false)
        .build();
    for line in lines {
        let entry = adw::ActionRow::builder()
            .title(line)
            .use_markup(false)
            .css_classes(["monospace"])
            .build();
        row.add_row(&entry);
    }
    row
}

pub fn plain_row(title: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .use_markup(false)
        .build()
}

pub fn button_row(buttons: &[&gtk::Button]) -> gtk::Box {
    let row = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .margin_top(12)
        .build();
    for button in buttons {
        button.add_css_class("pill");
        row.append(*button);
    }
    row
}

/// Starts the helper behind the password dialog, then tells how it went.
/// `on_done` runs once the system is active or set for the next boot.
pub fn apply(
    panel: &Rc<Panel>,
    action: Action,
    system: &Path,
    on_done: impl FnOnce() + 'static,
    on_not_done: impl FnOnce() + 'static,
) {
    let system: PathBuf = system.to_path_buf();
    let panel = panel.clone();
    gtk::glib::spawn_future_local(async move {
        let activated = system.clone();
        let outcome = gtk::gio::spawn_blocking(move || activate::activate(action, &activated))
            .await
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        match outcome {
            Outcome::Done => {
                let message = match action {
                    Action::Switch => "The new system is active",
                    Action::Boot => "The new system starts at the next boot",
                };
                panel.notices.add_toast(adw::Toast::new(message));
                on_done();
            }
            Outcome::Dismissed => on_not_done(),
            Outcome::NotAuthorised(commands) => {
                show_commands(&panel, &commands);
                on_not_done();
            }
            Outcome::Failed(problem) => {
                show_problem(&panel.notices, "Could not apply the system", problem);
                on_not_done();
            }
        }
    });
}

/// Without a password dialog the panel cannot become root; a terminal can.
fn show_commands(panel: &Rc<Panel>, commands: &str) {
    let dialog = adw::AlertDialog::new(
        Some("Could not ask for the password"),
        Some(
            "No password dialog is running on this desktop, or the password was not accepted. \
             These commands do the same in a terminal:",
        ),
    );
    let shown = gtk::Label::builder()
        .label(commands)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes(["monospace"])
        .build();
    dialog.set_extra_child(Some(&shown));
    dialog.set_prefer_wide_layout(true);
    dialog.add_response("close", "Close");
    dialog.add_response("copy", "Copy Commands");
    dialog.connect_response(Some("copy"), {
        let panel = panel.clone();
        let commands = commands.to_string();
        move |_, _| panel.notices.clipboard().set_text(&commands)
    });
    dialog.present(Some(&panel.notices));
}
