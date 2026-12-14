//! The pages shown beside the sidebar: one per option group, and search.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use crate::changes::Changes;
use crate::label::{BREADCRUMB_SEPARATOR, breadcrumb, by_label, first_sentence};
use crate::option_row::{option_row, plain_text_row, value_label};
use crate::options::{Group, OptionInfo, is_template_name};
use crate::search::search;
use crate::values::Values;

const SEARCH_PAGE_TAG: &str = "search";
/// A group page's tag is this followed by the group's path, one name per line.
const GROUP_PAGE_TAG: &str = "group\n";
const MOST_RESULTS_PER_LIST: usize = 50;
const ROWS_ADDED_PER_FRAME: usize = 40;

/// What a page needs to open further pages and to change options.
#[derive(Clone)]
pub struct Browser {
    pub root: Rc<Group>,
    pub values: Rc<RefCell<Values>>,
    pub changes: Rc<RefCell<Changes>>,
    /// Whether rows offer controls: the panel's file can be written and is imported.
    pub can_edit: Rc<Cell<bool>>,
    /// Called after each change a row makes.
    pub on_change: Rc<dyn Fn()>,
    pub navigation: adw::NavigationView,
    pub sidebar: adw::Sidebar,
}

pub fn show_top_level_group(browser: &Browser, path: &[String]) {
    if let Some(group) = browser.root.resolve(path) {
        browser.navigation.replace(&[group_page(browser, &group)]);
    }
}

/// Shows a page that keeps its state between visits, such as Changes.
pub fn show_page(browser: &Browser, page: &adw::NavigationPage) {
    if browser.navigation.visible_page().as_ref() != Some(page) {
        browser.navigation.replace(std::slice::from_ref(page));
    }
}

pub fn show_search(browser: &Browser) {
    let is_already_searching = browser
        .navigation
        .visible_page()
        .and_then(|page| page.tag())
        .is_some_and(|tag| tag == SEARCH_PAGE_TAG);
    if !is_already_searching {
        // Results come from every group, so none stays marked as the current one.
        browser.sidebar.set_selected(gtk::INVALID_LIST_POSITION);
        browser.navigation.push(&search_page(browser));
    }
}

/// Rebuilds the open group pages, for values that arrived after they were made
/// and after editing was turned on or off.
pub fn show_new_values(browser: &Browser) {
    let stack = browser.navigation.navigation_stack();
    for position in 0..stack.n_items() {
        let Some(page) = stack.item(position).and_downcast::<adw::NavigationPage>() else {
            continue;
        };
        let Some(path) = page.tag().and_then(|tag| group_path(&tag)) else {
            continue;
        };
        let layout = page.child().and_downcast::<adw::ToolbarView>();
        if let (Some(layout), Some(group)) = (layout, browser.root.resolve(&path)) {
            layout.set_content(Some(&group_contents(browser, &group)));
        }
    }
}

fn group_path(tag: &str) -> Option<Vec<String>> {
    let path = tag.strip_prefix(GROUP_PAGE_TAG)?;
    Some(path.split('\n').map(String::from).collect())
}

fn group_page(browser: &Browser, group: &Group) -> adw::NavigationPage {
    let title = shown_name(browser, &group.path);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::WindowTitle::new(&title, &group.path.join("."))));
    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&header);
    layout.set_content(Some(&group_contents(browser, group)));
    let page = adw::NavigationPage::new(&layout, &title);
    page.set_tag(Some(&format!("{GROUP_PAGE_TAG}{}", group.path.join("\n"))));
    page
}

fn group_contents(browser: &Browser, group: &Group) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();

    let set_here = set_options_within(browser, group);
    if !set_here.is_empty() {
        let in_configuration = adw::PreferencesGroup::new();
        in_configuration.set_title("In your configuration");
        for option in set_here {
            let names = browser.root.shown_names(&option.path);
            let subtitle = names[group.path.len()..names.len() - 1].join(BREADCRUMB_SEPARATOR);
            in_configuration.add(&option_row(browser, &option, &subtitle));
        }
        page.add(&in_configuration);
    }

    if let Some(option) = &group.option {
        let own_option = adw::PreferencesGroup::new();
        own_option.add(&option_row(
            browser,
            option,
            &first_sentence(&option.description),
        ));
        page.add(&own_option);
    }

    let option_paths = paths_in_label_order(group.leaf_options().map(|option| &option.path));
    if !option_paths.is_empty() {
        let options = adw::PreferencesGroup::new();
        add_rows_gradually(&options, option_paths, {
            let browser = browser.clone();
            move |path| {
                let group = browser.root.resolve(path)?;
                let option = group.option.as_ref()?;
                Some(option_row(
                    &browser,
                    option,
                    &first_sentence(&option.description),
                ))
            }
        });
        page.add(&options);
    }

    if group.template().is_some() {
        page.add(&named_entries(browser, group));
    }

    let subgroups_shown = group.subgroups().filter(|subgroup| {
        subgroup
            .path
            .last()
            .is_none_or(|name| !is_template_name(name))
    });
    let subgroup_paths = paths_in_label_order(subgroups_shown.map(|subgroup| &subgroup.path));
    if !subgroup_paths.is_empty() {
        let subgroups = adw::PreferencesGroup::new();
        add_rows_gradually(&subgroups, subgroup_paths, {
            let browser = browser.clone();
            move |path| {
                Some(group_row(
                    &browser,
                    browser.root.resolve(path)?.as_ref(),
                    "",
                ))
            }
        });
        page.add(&subgroups);
    }
    page
}

/// The entries of an attribute set of submodules (`users.users.chris`) that
/// the configuration or the panel sets, and a row that adds one.
fn named_entries(browser: &Browser, group: &Group) -> adw::PreferencesGroup {
    let section = adw::PreferencesGroup::new();
    section.set_title("Entries");
    let depth = group.path.len();
    let saved_or_staged = browser.changes.borrow().to_save();
    let mut names: Vec<String> = browser
        .values
        .borrow()
        .keys()
        .chain(saved_or_staged.keys())
        .filter(|path| path.len() > depth + 1 && path.starts_with(&group.path))
        .map(|path| path[depth].clone())
        .collect();
    names.sort();
    names.dedup();
    for name in names {
        let path = [group.path.as_slice(), std::slice::from_ref(&name)].concat();
        if let Some(entry) = browser.root.resolve(&path) {
            section.add(&group_row(browser, &entry, ""));
        }
    }
    section.add(&new_entry_row(browser, &group.path));
    section
}

fn new_entry_row(browser: &Browser, group_path: &[String]) -> adw::EntryRow {
    let row = adw::EntryRow::new();
    row.set_title("Add an entry by name");
    row.set_show_apply_button(true);
    row.connect_apply({
        let browser = browser.clone();
        let group_path = group_path.to_vec();
        move |row| {
            let name = row.text().trim().to_string();
            if name.is_empty() || name == "*" || is_template_name(&name) {
                row.add_css_class("error");
                return;
            }
            let path = [group_path.as_slice(), &[name]].concat();
            if let Some(entry) = browser.root.resolve(&path) {
                // Nothing is written until an option of the new entry is set.
                browser.navigation.push(&group_page(&browser, &entry));
            }
        }
    });
    row
}

/// The options in a group and its subgroups that the configuration sets, in path order.
fn set_options_within(browser: &Browser, group: &Group) -> Vec<OptionInfo> {
    let mut paths: Vec<Vec<String>> = browser
        .values
        .borrow()
        .keys()
        .filter(|path| path.starts_with(&group.path))
        .cloned()
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| group.resolve(&path[group.path.len()..])?.option.clone())
        .collect()
}

fn paths_in_label_order<'a>(paths: impl Iterator<Item = &'a Vec<String>>) -> Vec<Vec<String>> {
    let mut paths: Vec<Vec<String>> = paths.cloned().collect();
    paths.sort_by(|left, right| match (left.last(), right.last()) {
        (Some(left), Some(right)) => by_label(left, right),
        _ => left.cmp(right),
    });
    paths
}

/// Fills a list a few rows per frame. `services` has over a thousand groups;
/// making all their rows in one go freezes the window for about a second.
fn add_rows_gradually(
    list: &adw::PreferencesGroup,
    paths: Vec<Vec<String>>,
    make_row: impl Fn(&[String]) -> Option<adw::ActionRow> + 'static,
) {
    let list = list.downgrade();
    let mut remaining = paths.into_iter();
    let mut add_next_rows = move || {
        let Some(list) = list.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        for path in remaining.by_ref().take(ROWS_ADDED_PER_FRAME) {
            if let Some(row) = make_row(&path) {
                list.add(&row);
            }
        }
        if remaining.len() == 0 {
            gtk::glib::ControlFlow::Break
        } else {
            gtk::glib::ControlFlow::Continue
        }
    };
    if add_next_rows().is_continue() {
        gtk::glib::idle_add_local(add_next_rows);
    }
}

fn search_page(browser: &Browser) -> adw::NavigationPage {
    let entry = gtk::SearchEntry::new();
    entry.set_placeholder_text(Some("Search options"));
    entry.set_hexpand(true);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&adw::Clamp::builder().child(&entry).build()));

    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&header);
    layout.set_content(Some(&search_results(browser, "")));
    entry.connect_search_changed({
        let browser = browser.clone();
        let layout = layout.clone();
        move |entry| layout.set_content(Some(&search_results(&browser, &entry.text())))
    });

    let page = adw::NavigationPage::new(&layout, "Search");
    page.set_tag(Some(SEARCH_PAGE_TAG));
    page.connect_shown(move |_| {
        entry.grab_focus();
    });
    page
}

fn search_results(browser: &Browser, query: &str) -> gtk::Widget {
    if query.trim().is_empty() {
        return status(
            "Search options",
            "Type a name, such as firewall or openssh.",
        );
    }
    let results = search(&browser.root, query, MOST_RESULTS_PER_LIST);
    if results.groups.is_empty() && results.options.is_empty() {
        return status("No results", "No option or group has a name like that.");
    }

    let page = adw::PreferencesPage::new();
    if !results.groups.is_empty() {
        let groups = adw::PreferencesGroup::new();
        groups.set_title("Groups");
        for group in &results.groups {
            groups.add(&group_row(browser, group, &parent_breadcrumb(&group.path)));
        }
        page.add(&groups);
    }
    let options = adw::PreferencesGroup::new();
    options.set_title("Options");
    for option in results
        .options
        .iter()
        .filter_map(|group| group.option.as_ref())
    {
        options.add(&option_row(
            browser,
            option,
            &parent_breadcrumb(&option.path),
        ));
    }
    if !results.options.is_empty() {
        page.add(&options);
    }
    page.upcast()
}

fn status(title: &str, description: &str) -> gtk::Widget {
    let page = adw::StatusPage::new();
    page.set_icon_name(Some("system-search-symbolic"));
    page.set_title(title);
    page.set_description(Some(description));
    page.upcast()
}

fn shown_name(browser: &Browser, path: &[String]) -> String {
    browser.root.shown_names(path).pop().unwrap_or_default()
}

fn parent_breadcrumb(path: &[String]) -> String {
    breadcrumb(&path[..path.len().saturating_sub(1)])
}

/// A row that opens the page of a group.
fn group_row(browser: &Browser, group: &Group, subtitle: &str) -> adw::ActionRow {
    let row = plain_text_row(&shown_name(browser, &group.path), subtitle);
    row.add_suffix(&value_label(&group.option_count().to_string()));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    row.connect_activated({
        let browser = browser.clone();
        let path = group.path.clone();
        move |_| {
            if let Some(group) = browser.root.resolve(&path) {
                browser.navigation.push(&group_page(&browser, &group));
            }
        }
    });
    row
}
