//! The pages shown beside the sidebar: one per option group, and search.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;

use crate::details;
use crate::label::{breadcrumb, by_label, first_sentence, plain_label};
use crate::options::{Group, OptionInfo};
use crate::search::search;
use crate::values::{SetValue, Values};

const SEARCH_PAGE_TAG: &str = "search";
/// A group page's tag is this followed by the group's path, one name per line.
const GROUP_PAGE_TAG: &str = "group\n";
const MOST_RESULTS_PER_LIST: usize = 50;
const DESCRIPTION_LINES_ON_A_ROW: i32 = 2;
const WIDEST_VALUE_IN_CHARACTERS: i32 = 24;
const ROWS_ADDED_PER_FRAME: usize = 40;

/// What a page needs to open further pages.
#[derive(Clone)]
pub struct Browser {
    pub root: Rc<Group>,
    pub values: Rc<RefCell<Values>>,
    pub navigation: adw::NavigationView,
    pub sidebar: adw::Sidebar,
}

pub fn show_top_level_group(browser: &Browser, path: &[String]) {
    if let Some(group) = browser.root.find(path) {
        browser.navigation.replace(&[group_page(browser, group)]);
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

/// Rebuilds the open group pages, for values that arrived after they were made.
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
        if let (Some(layout), Some(group)) = (layout, browser.root.find(&path)) {
            layout.set_content(Some(&group_contents(browser, group)));
        }
    }
}

fn group_path(tag: &str) -> Option<Vec<String>> {
    let path = tag.strip_prefix(GROUP_PAGE_TAG)?;
    Some(path.split('\n').map(String::from).collect())
}

fn group_page(browser: &Browser, group: &Group) -> adw::NavigationPage {
    let name = group.path.last().map(String::as_str).unwrap_or_default();
    let title = plain_label(name);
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
            let subtitle = breadcrumb(&option.path[group.path.len()..option.path.len() - 1]);
            in_configuration.add(&option_row(browser, option, &subtitle));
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
                let option = browser.root.find(path)?.option.as_ref()?;
                Some(option_row(
                    &browser,
                    option,
                    &first_sentence(&option.description),
                ))
            }
        });
        page.add(&options);
    }

    let subgroup_paths = paths_in_label_order(group.subgroups().map(|subgroup| &subgroup.path));
    if !subgroup_paths.is_empty() {
        let subgroups = adw::PreferencesGroup::new();
        add_rows_gradually(&subgroups, subgroup_paths, {
            let browser = browser.clone();
            move |path| Some(group_row(&browser, browser.root.find(path)?, ""))
        });
        page.add(&subgroups);
    }
    page
}

/// The options in a group and its subgroups that the configuration sets, in path order.
fn set_options_within<'a>(browser: &Browser, group: &'a Group) -> Vec<&'a OptionInfo> {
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
        .filter_map(|path| group.find(&path[group.path.len()..])?.option.as_ref())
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

fn parent_breadcrumb(path: &[String]) -> String {
    breadcrumb(&path[..path.len().saturating_sub(1)])
}

/// A row for one option: its label, a line of explanation, and the value the
/// configuration gives it, else its default, dimmed. Pressing it opens the
/// option's details.
fn option_row(browser: &Browser, option: &OptionInfo, subtitle: &str) -> adw::ActionRow {
    let name = option.path.last().map(String::as_str).unwrap_or_default();
    let row = plain_text_row(&plain_label(name), subtitle);
    let set_value = browser.values.borrow().get(&option.path).cloned();
    match (&set_value, &option.default) {
        (Some(set_value), _) => row.add_suffix(&set_value_label(set_value)),
        (None, Some(default)) => row.add_suffix(&value_label(&first_line(default))),
        (None, None) => {}
    }
    row.set_activatable(true);
    row.connect_activated({
        let option = option.clone();
        move |row| details::present(&option, set_value.as_ref(), row)
    });
    row
}

fn set_value_label(set_value: &SetValue) -> gtk::Label {
    let label = value_label(&set_value.shown());
    label.remove_css_class("dim-label");
    label
}

/// A row that opens the page of a group.
fn group_row(browser: &Browser, group: &Group, subtitle: &str) -> adw::ActionRow {
    let name = group.path.last().map(String::as_str).unwrap_or_default();
    let row = plain_text_row(&plain_label(name), subtitle);
    row.add_suffix(&value_label(&group.option_count().to_string()));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    row.connect_activated({
        let browser = browser.clone();
        let path = group.path.clone();
        move |_| {
            if let Some(group) = browser.root.find(&path) {
                browser.navigation.push(&group_page(&browser, group));
            }
        }
    });
    row
}

/// Option names and descriptions contain `<` and `&`, which a row would
/// otherwise read as markup.
fn plain_text_row(title: &str, subtitle: &str) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_use_markup(false);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_subtitle_lines(DESCRIPTION_LINES_ON_A_ROW);
    row
}

fn value_label(value: &str) -> gtk::Label {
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
