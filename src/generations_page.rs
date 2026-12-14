//! The Generations page: the systems this machine has had, and going back to one.

use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use crate::activate::Action;
use crate::generations::{self, Generation};
use crate::panel::Panel;
use crate::system_diff;
use crate::system_view::{self, button_row};

const TITLE: &str = "Generations";
const DATE_FORMAT: &str = "%e %B %Y, %H:%M";

pub struct GenerationsPage {
    panel: Rc<Panel>,
    pub page: adw::NavigationPage,
    layout: adw::ToolbarView,
}

impl GenerationsPage {
    pub fn new(panel: &Rc<Panel>) -> Rc<GenerationsPage> {
        let layout = adw::ToolbarView::new();
        layout.add_top_bar(&adw::HeaderBar::new());
        let page = adw::NavigationPage::new(&layout, TITLE);
        Rc::new(GenerationsPage {
            panel: panel.clone(),
            page,
            layout,
        })
    }

    /// Reads the generations afresh.
    pub fn show(self: &Rc<Self>) {
        let content: gtk::Widget = match generations::list() {
            Ok(list) => self.list_view(&list).upcast(),
            Err(problem) => adw::StatusPage::builder()
                .icon_name("dialog-error-symbolic")
                .title("Could not read the generations")
                .description(gtk::glib::markup_escape_text(&problem))
                .build()
                .upcast(),
        };
        self.layout.set_content(Some(&content));
    }

    fn list_view(self: &Rc<Self>, list: &[Generation]) -> adw::PreferencesPage {
        let group = adw::PreferencesGroup::new();
        group.set_description(Some(
            "Each time a system is made active, it becomes a new generation. \
             An earlier one can be used again.",
        ));
        for generation in list {
            group.add(&self.generation_row(generation));
        }
        let page = adw::PreferencesPage::new();
        page.add(&group);
        page
    }

    fn generation_row(self: &Rc<Self>, generation: &Generation) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(format!("Generation {}", generation.number))
            .subtitle(summary(generation))
            .use_markup(false)
            .build();
        for (is_marked, tag) in [
            (generation.is_running, "Running"),
            (generation.is_default, "Next boot"),
        ] {
            if is_marked {
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(tag)
                        .css_classes(["dim-label"])
                        .build(),
                );
            }
        }
        // Running and starting at the next boot: there is nothing to make of it.
        if generation.is_running && generation.is_default {
            return row;
        }
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        row.set_activatable(true);
        row.connect_activated({
            let generations = self.clone();
            let generation = generation.clone();
            move |_| generations.open(&generation)
        });
        row
    }

    /// What going back to `generation` changes, and the buttons that do it.
    fn open(self: &Rc<Self>, generation: &Generation) {
        let layout = adw::ToolbarView::new();
        layout.add_top_bar(&adw::HeaderBar::new());
        let comparing = adw::StatusPage::builder()
            .title("Comparing with the running system")
            .build();
        comparing.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&comparing))));
        layout.set_content(Some(&comparing));
        let page = adw::NavigationPage::new(&layout, &format!("Generation {}", generation.number));
        self.panel.browser.navigation.push(&page);

        let generations = self.clone();
        let generation = generation.clone();
        gtk::glib::spawn_future_local(async move {
            let compared = generation.system.clone();
            let diff = gio::spawn_blocking(move || system_diff::compare(&compared))
                .await
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            let content = adw::PreferencesPage::new();
            let about = adw::PreferencesGroup::new();
            about.set_description(Some(&summary(&generation)));
            content.add(&about);
            match diff {
                Ok(diff) => {
                    for group in system_view::diff_groups(&diff) {
                        content.add(&group);
                    }
                }
                Err(problem) => about.add(&system_view::plain_row(&problem)),
            }
            let boot = gtk::Button::with_label("Use on Next Boot");
            let switch = gtk::Button::with_label("Switch to This Generation");
            switch.add_css_class("suggested-action");
            // It already is the one the next boot starts, or the one running.
            boot.set_visible(!generation.is_default);
            switch.set_visible(!generation.is_running);
            for (button, action) in [(&boot, Action::Boot), (&switch, Action::Switch)] {
                button.connect_clicked({
                    let generations = generations.clone();
                    let generation = generation.clone();
                    move |_| generations.use_generation(&generation, action)
                });
            }
            let actions = adw::PreferencesGroup::new();
            actions.add(&button_row(&[&boot, &switch]));
            content.add(&actions);
            layout.set_content(Some(&content));
        });
    }

    fn use_generation(self: &Rc<Self>, generation: &Generation, action: Action) {
        let done = {
            let generations = self.clone();
            move || {
                generations.panel.browser.navigation.pop();
                generations.panel.read_applied();
                generations.show();
            }
        };
        system_view::apply(&self.panel, action, &generation.system, done, || {});
    }
}

/// "3 December 2026, 14:02 · NixOS 26.05.1234 · Linux 6.12.8"
fn summary(generation: &Generation) -> String {
    let created = generation
        .created
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|since| gtk::glib::DateTime::from_unix_local(since.as_secs() as i64).ok())
        .and_then(|date| date.format(DATE_FORMAT).ok())
        .map(|date| date.trim().to_string());
    let nixos = generation
        .nixos_version
        .as_ref()
        .map(|version| format!("NixOS {version}"));
    let kernel = generation
        .kernel_version
        .as_ref()
        .map(|version| format!("Linux {version}"));
    [created, nixos, kernel]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}
