mod activate;
mod applied;
mod build;
mod changes;
mod changes_page;
mod configuration;
mod control;
mod details;
mod generations;
mod generations_page;
mod import_edit;
mod label;
mod list_entries;
mod list_page;
mod nix_dialog;
mod nix_text;
mod option_row;
mod options;
mod pages;
mod panel;
mod panel_file;
mod search;
mod setup;
mod system_diff;
mod system_view;
mod values;
mod window;

use adw::prelude::*;

const APPLICATION_ID: &str = "io.github.schotjechrisman.NixosConfigurationPanel";

/// Where the panel's NixOS module links the system's own option list.
const SYSTEM_OPTION_LIST: &str = "/etc/nixos-configuration-panel/options.json";

fn main() -> gtk::glib::ExitCode {
    let option_list = std::env::args()
        .nth(1)
        .unwrap_or_else(|| SYSTEM_OPTION_LIST.to_string());

    let application = adw::Application::new(Some(APPLICATION_ID), Default::default());
    application.connect_activate(move |application| {
        window::present(application, load_options(&option_list));
    });
    // The only argument is the option list, read above; GTK gets none to parse.
    application.run_with_args::<&str>(&[])
}

fn load_options(file: &str) -> Result<options::Group, String> {
    let json = std::fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
    options::parse(&json).map_err(|error| format!("{file}: {error}"))
}
