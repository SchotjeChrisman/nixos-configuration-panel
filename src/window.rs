//! The main window: a sidebar of top-level groups beside the pages.

use std::rc::Rc;

use adw::prelude::*;

use crate::label::{by_label, plain_label};
use crate::options::Group;
use crate::pages::{self, Browser};

const WINDOW_TITLE: &str = "Configuration";
const DEFAULT_WIDTH: i32 = 1080;
const DEFAULT_HEIGHT: i32 = 740;

pub fn present(application: &adw::Application, options: Result<Group, String>) {
    let content = match options {
        Ok(root) => browser_layout(Rc::new(root)),
        Err(problem) => missing_option_list(&problem),
    };
    let window = adw::ApplicationWindow::new(application);
    window.set_title(Some(WINDOW_TITLE));
    window.set_default_size(DEFAULT_WIDTH, DEFAULT_HEIGHT);
    window.set_content(Some(&content));
    window.present();
}

fn browser_layout(root: Rc<Group>) -> gtk::Widget {
    let browser = Browser {
        root,
        navigation: adw::NavigationView::new(),
        sidebar: adw::Sidebar::new(),
    };
    let split_view = adw::NavigationSplitView::new();
    split_view.set_sidebar(Some(&sidebar_page(&browser)));
    split_view.set_content(Some(&adw::NavigationPage::new(
        &browser.navigation,
        WINDOW_TITLE,
    )));
    split_view.upcast()
}

fn sidebar_page(browser: &Browser) -> adw::NavigationPage {
    let search_button = gtk::Button::from_icon_name("system-search-symbolic");
    search_button.set_tooltip_text(Some("Search"));
    search_button.connect_clicked({
        let browser = browser.clone();
        move |_| pages::show_search(&browser)
    });
    let header = adw::HeaderBar::new();
    header.pack_start(&search_button);

    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&header);
    fill_group_list(browser);
    layout.set_content(Some(&browser.sidebar));
    adw::NavigationPage::new(&layout, WINDOW_TITLE)
}

fn fill_group_list(browser: &Browser) {
    let mut top_level: Vec<Vec<String>> = browser
        .root
        .children
        .values()
        .map(|group| group.path.clone())
        .collect();
    top_level.sort_by(|left, right| by_label(&left[0], &right[0]));

    let section = adw::SidebarSection::new();
    for path in &top_level {
        let name = &path[0];
        let item = adw::SidebarItem::new(&plain_label(name));
        item.set_icon_name(Some(icon_for(name)));
        section.append(item);
    }
    browser.sidebar.append(section);

    if let Some(first) = top_level.first() {
        pages::show_top_level_group(browser, first);
    }
    browser.sidebar.connect_activated({
        let browser = browser.clone();
        move |_, index| pages::show_top_level_group(&browser, &top_level[index as usize])
    });
}

/// Stock Adwaita icons for the option groups every NixOS system has.
fn icon_for(top_level_group: &str) -> &'static str {
    match top_level_group {
        "boot" => "preferences-system-symbolic",
        "environment" => "folder-symbolic",
        "fileSystems" | "swapDevices" | "zramSwap" => "drive-harddisk-symbolic",
        "fonts" => "font-x-generic-symbolic",
        "hardware" | "power" | "powerManagement" => "computer-symbolic",
        "networking" => "network-wired-symbolic",
        "nix" | "nixpkgs" => "package-x-generic-symbolic",
        "programs" => "utilities-terminal-symbolic",
        "security" => "security-high-symbolic",
        "services" => "network-server-symbolic",
        "time" | "location" | "i18n" => "preferences-system-time-symbolic",
        "users" => "system-users-symbolic",
        "console" | "virtualisation" | "containers" => "video-display-symbolic",
        _ => "emblem-system-symbolic",
    }
}

/// Shown instead of the browser when there is nothing to browse.
fn missing_option_list(problem: &str) -> gtk::Widget {
    let status = adw::StatusPage::new();
    status.set_icon_name(Some("dialog-warning-symbolic"));
    status.set_title("No option list");
    status.set_description(Some(&gtk::glib::markup_escape_text(&format!(
        "{problem}\n\nThe panel reads the options of this system from a file its NixOS \
         module provides. Enable programs.nixos-configuration-panel, or start the panel \
         with the path of an options.json."
    ))));

    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&adw::HeaderBar::new());
    layout.set_content(Some(&status));
    layout.upcast()
}
