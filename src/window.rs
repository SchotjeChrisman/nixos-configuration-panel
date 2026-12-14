//! The main window: a sidebar of top-level groups beside the pages.

use std::rc::Rc;

use adw::prelude::*;

use crate::changes_page::ChangesPage;
use crate::generations_page::GenerationsPage;
use crate::label::{by_label, plain_label};
use crate::options::Group;
use crate::pages;
use crate::panel::Panel;

const WINDOW_TITLE: &str = "Configuration";
const DEFAULT_WIDTH: i32 = 1080;
const DEFAULT_HEIGHT: i32 = 740;

pub fn present(application: &adw::Application, options: Result<Group, String>) {
    let window = adw::ApplicationWindow::new(application);
    window.set_title(Some(WINDOW_TITLE));
    window.set_default_size(DEFAULT_WIDTH, DEFAULT_HEIGHT);
    match options {
        Ok(root) => {
            let panel = Panel::new(Rc::new(root));
            window.set_content(Some(&browser_layout(&panel)));
            ask_before_closing_unsaved(&window, &panel);
            panel.start();
        }
        Err(problem) => window.set_content(Some(&missing_option_list(&problem))),
    }
    window.present();
}

fn browser_layout(panel: &Rc<Panel>) -> gtk::Widget {
    let browser = &panel.browser;
    panel
        .reading
        .set_tooltip_text(Some("Reading the configuration"));
    keep_banner_under_header(&panel.banner, &browser.navigation);
    let split_view = adw::NavigationSplitView::new();
    split_view.set_sidebar(Some(&sidebar_page(panel)));
    split_view.set_content(Some(&adw::NavigationPage::new(
        &browser.navigation,
        WINDOW_TITLE,
    )));
    panel.notices.set_child(Some(&split_view));
    panel.notices.clone().upcast()
}

/// Every page has a header of its own, so the banner moves to the page shown,
/// where libadwaita puts banners: just below the header.
fn keep_banner_under_header(banner: &adw::Banner, navigation: &adw::NavigationView) {
    navigation.connect_visible_page_notify({
        let banner = banner.clone();
        move |navigation| {
            let Some(layout) = navigation
                .visible_page()
                .and_then(|page| page.child())
                .and_downcast::<adw::ToolbarView>()
            else {
                return;
            };
            let current = banner
                .ancestor(adw::ToolbarView::static_type())
                .and_downcast::<adw::ToolbarView>();
            if current.as_ref() == Some(&layout) {
                return;
            }
            if let Some(current) = current {
                current.remove(&banner);
            }
            layout.add_top_bar(&banner);
        }
    });
}

fn ask_before_closing_unsaved(window: &adw::ApplicationWindow, panel: &Rc<Panel>) {
    window.connect_close_request({
        let panel = panel.clone();
        move |window| {
            let unsaved = panel.unsaved_count();
            if unsaved == 0 {
                return gtk::glib::Propagation::Proceed;
            }
            let dialog = adw::AlertDialog::new(
                Some("Save changes?"),
                Some(&if unsaved == 1 {
                    "1 change has not been saved.".to_string()
                } else {
                    format!("{unsaved} changes have not been saved.")
                }),
            );
            dialog.add_response("cancel", "Cancel");
            dialog.add_response("discard", "Discard");
            dialog.add_response("save", "Save");
            dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
            dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
            dialog.set_default_response(Some("save"));
            dialog.connect_response(None, {
                let panel = panel.clone();
                let window = window.clone();
                move |_, response| match response {
                    "discard" => {
                        panel.discard();
                        window.close();
                    }
                    "save" if panel.save() => window.close(),
                    _ => {}
                }
            });
            dialog.present(Some(window));
            gtk::glib::Propagation::Stop
        }
    });
}

fn sidebar_page(panel: &Rc<Panel>) -> adw::NavigationPage {
    let browser = &panel.browser;
    let search_button = gtk::Button::from_icon_name("system-search-symbolic");
    search_button.set_tooltip_text(Some("Search"));
    search_button.connect_clicked({
        let browser = browser.clone();
        move |_| pages::show_search(&browser)
    });
    let header = adw::HeaderBar::new();
    header.pack_start(&search_button);
    header.pack_end(&panel.reading);

    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&header);
    fill_sidebar(panel);
    layout.set_content(Some(&browser.sidebar));
    adw::NavigationPage::new(&layout, WINDOW_TITLE)
}

/// The Changes and Generations pages first, then the groups of the
/// configuration's own modules, then one item per top-level group of NixOS.
fn fill_sidebar(panel: &Rc<Panel>) {
    let browser = &panel.browser;
    let changes = ChangesPage::new(panel);
    let generations = GenerationsPage::new(panel);
    let system = adw::SidebarSection::new();
    let changes_item = adw::SidebarItem::new("Changes");
    changes_item.set_icon_name(Some("document-edit-symbolic"));
    changes_item.set_suffix(Some(&panel.changes_count));
    let generations_item = adw::SidebarItem::new("Generations");
    generations_item.set_icon_name(Some("document-open-recent-symbolic"));
    system.append(changes_item);
    system.append(generations_item);
    let items_before_groups = system.items().n_items();
    browser.sidebar.append(system);

    let mut own_modules: Vec<Vec<String>> = browser
        .root
        .own_module_groups()
        .into_iter()
        .map(|group| group.path.clone())
        .collect();
    own_modules.sort_by(|left, right| by_label(&left[left.len() - 1], &right[right.len() - 1]));
    let mut top_level: Vec<Vec<String>> = browser
        .root
        .children
        .values()
        .map(|group| group.path.clone())
        .filter(|path| !own_modules.contains(path))
        .collect();
    top_level.sort_by(|left, right| by_label(&left[0], &right[0]));

    if !own_modules.is_empty() {
        browser
            .sidebar
            .append(group_section("Your modules", &own_modules));
    }
    browser.sidebar.append(group_section("Options", &top_level));
    let groups = [own_modules, top_level].concat();

    if let Some(first) = groups.first() {
        browser.sidebar.set_selected(items_before_groups);
        pages::show_sidebar_group(browser, first);
    }
    browser.sidebar.connect_activated({
        let browser = browser.clone();
        move |_, index| match index {
            0 => {
                changes.show();
                pages::show_page(&browser, &changes.page);
            }
            1 => {
                generations.show();
                pages::show_page(&browser, &generations.page);
            }
            _ => {
                pages::show_sidebar_group(&browser, &groups[(index - items_before_groups) as usize])
            }
        }
    });
}

fn group_section(title: &str, paths: &[Vec<String>]) -> adw::SidebarSection {
    let section = adw::SidebarSection::new();
    section.set_title(Some(title));
    for path in paths {
        let name = &path[path.len() - 1];
        let item = adw::SidebarItem::new(&plain_label(name));
        item.set_icon_name(Some(icon_for(name)));
        section.append(item);
    }
    section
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
