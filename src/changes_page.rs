//! The Changes page: what changed since the panel last applied a system,
//! building the configuration as the user, what that would change, and
//! making it active. Nothing becomes active before it was shown here.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use crate::activate::Action;
use crate::applied::Difference;
use crate::build::{self, Progress};
use crate::changes::Setting;
use crate::label::BREADCRUMB_SEPARATOR;
use crate::option_row::{plain_text_row, value_label};
use crate::options::Group;
use crate::panel::{Panel, show_problem};
use crate::system_diff::{self, SystemDiff};
use crate::system_view::{self, button_row, plain_row};
use crate::values::display;

const TITLE: &str = "Changes";
const STATE_FOLDER: &str = "nixos-configuration-panel";
/// The link that keeps the built system from garbage collection until it is applied.
const BUILT_SYSTEM_LINK: &str = "built-system";
const LOG_DIALOG_WIDTH: i32 = 760;
const LOG_DIALOG_HEIGHT: i32 = 560;

enum Stage {
    Ready,
    Building(gio::Subprocess),
    Built { system: PathBuf, view: gtk::Widget },
    Failed,
    Applying,
}

pub struct ChangesPage {
    panel: Rc<Panel>,
    pub page: adw::NavigationPage,
    layout: adw::ToolbarView,
    stage: RefCell<Stage>,
}

impl ChangesPage {
    pub fn new(panel: &Rc<Panel>) -> Rc<ChangesPage> {
        let layout = adw::ToolbarView::new();
        layout.add_top_bar(&adw::HeaderBar::new());
        let page = adw::NavigationPage::new(&layout, TITLE);
        Rc::new(ChangesPage {
            panel: panel.clone(),
            page,
            layout,
            stage: RefCell::new(Stage::Ready),
        })
    }

    /// Lists the changes afresh, unless a build or its result is on show.
    pub fn show(self: &Rc<Self>) {
        if matches!(*self.stage.borrow(), Stage::Ready) {
            self.layout.set_content(Some(&self.ready_view()));
        }
    }

    fn ready_view(self: &Rc<Self>) -> gtk::Widget {
        let page = adw::PreferencesPage::new();
        let made = adw::PreferencesGroup::new();
        made.set_title("Made in the panel");
        made.set_description(Some(
            "Since the panel last applied a system. Edits to your own files are built too.",
        ));
        let differences = self.panel.differences();
        if differences.is_empty() {
            made.add(&plain_row("None"));
        }
        for difference in &differences {
            made.add(&difference_row(&self.panel.browser.root, difference));
        }
        page.add(&made);

        let build = gtk::Button::with_label(if self.panel.unsaved_count() > 0 {
            "Save and Build"
        } else {
            "Build"
        });
        build.add_css_class("suggested-action");
        build.set_sensitive(self.panel.configuration().is_some());
        build.connect_clicked({
            let changes = self.clone();
            move |_| changes.build()
        });
        let discard = gtk::Button::with_label("Discard Changes");
        discard.add_css_class("destructive-action");
        discard.set_visible(!differences.is_empty() && self.panel.knows_applied());
        discard.connect_clicked({
            let changes = self.clone();
            let count = differences.len();
            move |_| changes.confirm_discard(count)
        });
        let actions = adw::PreferencesGroup::new();
        actions.add(&button_row(&[&discard, &build]));
        page.add(&actions);
        page.upcast()
    }

    fn confirm_discard(self: &Rc<Self>, count: usize) {
        let heading = if count == 1 {
            "Discard 1 change?".to_string()
        } else {
            format!("Discard {count} changes?")
        };
        let dialog = adw::AlertDialog::new(
            Some(&heading),
            Some(
                "The panel's options go back to the values of the system applied last. \
                 Edits to your own files are kept.",
            ),
        );
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("discard", "Discard");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.connect_response(Some("discard"), {
            let changes = self.clone();
            move |_, _| {
                if changes.panel.return_to_applied() {
                    changes.show();
                }
            }
        });
        dialog.present(Some(&self.panel.notices));
    }

    fn build(self: &Rc<Self>) {
        if self.panel.unsaved_count() > 0 && !self.panel.save() {
            return;
        }
        let Some(configuration) = self.panel.configuration().cloned() else {
            return;
        };
        let out_link = gtk::glib::user_data_dir()
            .join(STATE_FOLDER)
            .join(BUILT_SYSTEM_LINK);
        if let Some(folder) = out_link.parent()
            && let Err(error) = std::fs::create_dir_all(folder)
        {
            return show_problem(&self.panel.notices, "Could not build", error.to_string());
        }
        let command = build::command(&configuration, &out_link);
        let arguments: Vec<&std::ffi::OsStr> =
            command.iter().map(|part| part.as_os_str()).collect();
        let flags = gio::SubprocessFlags::STDERR_PIPE | gio::SubprocessFlags::STDOUT_SILENCE;
        let process = match gio::Subprocess::newv(&arguments, flags) {
            Ok(process) => process,
            Err(error) => {
                return show_problem(&self.panel.notices, "Could not build", error.to_string());
            }
        };
        let view = BuildingView::new({
            let changes = self.clone();
            let process = process.clone();
            move || {
                process.force_exit();
                changes.back_to_ready();
            }
        });
        self.layout.set_content(Some(&view.status));
        *self.stage.borrow_mut() = Stage::Building(process.clone());

        let changes = self.clone();
        gtk::glib::spawn_future_local(async move {
            let Some(errors) = process.stderr_pipe() else {
                return;
            };
            let reader = gio::DataInputStream::new(&errors);
            let mut progress = Progress::default();
            while let Ok(Some(line)) = reader
                .read_line_utf8_future(gtk::glib::Priority::DEFAULT)
                .await
            {
                progress.read_line(&line);
                view.show(&progress);
            }
            // The exit status is read below; an error here only means it is gone.
            let _ = process.wait_future().await;
            let is_still_this_build =
                matches!(&*changes.stage.borrow(), Stage::Building(current) if *current == process);
            if !is_still_this_build {
                return;
            }
            if !process.is_successful() {
                return changes.show_failure(progress);
            }
            match std::fs::canonicalize(&out_link) {
                Ok(system) => changes.show_result(system).await,
                Err(error) => {
                    show_problem(
                        &changes.panel.notices,
                        "Could not find the built system",
                        error.to_string(),
                    );
                    changes.back_to_ready();
                }
            }
        });
    }

    async fn show_result(self: &Rc<Self>, system: PathBuf) {
        let compared = system.clone();
        let diff = gio::spawn_blocking(move || system_diff::compare(&compared))
            .await
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        let view = self.result_view(&system, &diff);
        self.layout.set_content(Some(&view));
        *self.stage.borrow_mut() = Stage::Built { system, view };
    }

    fn result_view(
        self: &Rc<Self>,
        system: &std::path::Path,
        diff: &Result<SystemDiff, String>,
    ) -> gtk::Widget {
        let page = adw::PreferencesPage::new();
        let built = adw::PreferencesGroup::new();
        built.set_title("Built");
        built.set_description(Some(
            "Nothing is active yet. This is what applying the new system changes.",
        ));
        let path = plain_text_row("New system", &system.display().to_string());
        path.add_css_class("property");
        path.set_subtitle_selectable(true);
        built.add(&path);
        page.add(&built);
        match diff {
            Ok(diff) => {
                for group in system_view::diff_groups(diff) {
                    page.add(&group);
                }
            }
            Err(problem) => {
                let unknown = adw::PreferencesGroup::new();
                unknown.add(&plain_text_row(
                    "Could not compare with the running system",
                    problem,
                ));
                page.add(&unknown);
            }
        }

        let boot = gtk::Button::with_label("Apply on Next Boot");
        let switch = gtk::Button::with_label("Switch Now");
        switch.add_css_class("suggested-action");
        for (button, action) in [(&boot, Action::Boot), (&switch, Action::Switch)] {
            button.connect_clicked({
                let changes = self.clone();
                move |_| changes.apply(action)
            });
        }
        let actions = adw::PreferencesGroup::new();
        actions.add(&button_row(&[&boot, &switch]));
        page.add(&actions);
        page.upcast()
    }

    fn apply(self: &Rc<Self>, action: Action) {
        let (system, view) = match &*self.stage.borrow() {
            Stage::Built { system, view } => (system.clone(), view.clone()),
            _ => return,
        };
        let applying = adw::StatusPage::builder()
            .title("Applying")
            .description("Waiting for the password, then making the new system active.")
            .build();
        applying.set_paintable(Some(&adw::SpinnerPaintable::new(Some(&applying))));
        self.layout.set_content(Some(&applying));
        let previous = std::mem::replace(&mut *self.stage.borrow_mut(), Stage::Applying);

        let done = {
            let changes = self.clone();
            move || {
                changes.panel.read_applied();
                changes.back_to_ready();
            }
        };
        let not_done = {
            let changes = self.clone();
            move || {
                changes.layout.set_content(Some(&view));
                *changes.stage.borrow_mut() = previous;
            }
        };
        system_view::apply(&self.panel, action, &system, done, not_done);
    }

    fn show_failure(self: &Rc<Self>, progress: Progress) {
        let failed = adw::StatusPage::builder()
            .icon_name("dialog-error-symbolic")
            .title("The build failed")
            .description(gtk::glib::markup_escape_text(
                &progress
                    .first_error()
                    .unwrap_or_else(|| "Nix stopped without saying why.".to_string()),
            ))
            .build();
        let log = gtk::Button::with_label("Show Log");
        let again = gtk::Button::with_label("Build Again");
        again.add_css_class("suggested-action");
        let lines: Vec<String> = progress.log.into_iter().collect();
        log.connect_clicked({
            let changes = self.clone();
            move |_| show_log(&changes.panel, &lines.join("\n"))
        });
        again.connect_clicked({
            let changes = self.clone();
            move |_| changes.build()
        });
        failed.set_child(Some(&button_row(&[&log, &again])));
        self.layout.set_content(Some(&failed));
        *self.stage.borrow_mut() = Stage::Failed;
    }

    fn back_to_ready(self: &Rc<Self>) {
        *self.stage.borrow_mut() = Stage::Ready;
        self.show();
    }
}

/// Live progress of a build, with a way to stop it.
struct BuildingView {
    status: adw::StatusPage,
    bar: gtk::ProgressBar,
    current: gtk::Label,
}

impl BuildingView {
    fn new(cancel: impl Fn() + 'static) -> BuildingView {
        let bar = gtk::ProgressBar::new();
        let current = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .css_classes(["dim-label"])
            .build();
        let stop = gtk::Button::with_label("Cancel");
        stop.connect_clicked(move |_| cancel());
        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&bar);
        content.append(&current);
        content.append(&button_row(&[&stop]));
        let status = adw::StatusPage::builder()
            .title("Building the new system")
            .description("As your own user; nothing becomes active.")
            .child(
                &adw::Clamp::builder()
                    .maximum_size(420)
                    .child(&content)
                    .build(),
            )
            .build();
        BuildingView {
            status,
            bar,
            current,
        }
    }

    fn show(&self, progress: &Progress) {
        match progress.fraction() {
            Some(fraction) => {
                self.bar.set_fraction(fraction);
                self.bar.set_text(Some(&format!(
                    "{} of {} built",
                    progress.builds_done, progress.builds_expected
                )));
                self.bar.set_show_text(true);
            }
            None => self.bar.pulse(),
        }
        self.current.set_label(&progress.current);
    }
}

fn difference_row(root: &Group, difference: &Difference) -> adw::ActionRow {
    let mut names = root.shown_names(&difference.option);
    let name = names.pop().unwrap_or_default();
    let row = plain_text_row(&name, &names.join(BREADCRUMB_SEPARATOR));
    let shown = |setting: &Option<Setting>| match setting {
        None => "Not set by the panel".to_string(),
        Some(Setting::Value { value }) => display(value),
        Some(Setting::Additions { add, .. }) => {
            let entries: Vec<String> = add.iter().map(display).collect();
            format!("Adds {}", entries.join(", "))
        }
        Some(Setting::Nix { nix, .. }) => {
            format!("Nix: {}", nix.lines().next().unwrap_or_default())
        }
    };
    let label = value_label(&format!(
        "{} → {}",
        shown(&difference.before),
        shown(&difference.after)
    ));
    label.remove_css_class("dim-label");
    row.add_suffix(&label);
    row
}

fn show_log(panel: &Rc<Panel>, log: &str) {
    let text = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(12)
        .right_margin(12)
        .top_margin(12)
        .bottom_margin(12)
        .build();
    text.buffer().set_text(log);
    let scrolled = gtk::ScrolledWindow::builder()
        .child(&text)
        .vexpand(true)
        .build();
    let layout = adw::ToolbarView::new();
    layout.add_top_bar(&adw::HeaderBar::new());
    layout.set_content(Some(&scrolled));
    let dialog = adw::Dialog::builder()
        .title("Build Log")
        .content_width(LOG_DIALOG_WIDTH)
        .content_height(LOG_DIALOG_HEIGHT)
        .child(&layout)
        .build();
    dialog.present(Some(&panel.notices));
    // The end of the log is where the failure is.
    gtk::glib::idle_add_local_once(move || {
        let adjustment = scrolled.vadjustment();
        adjustment.set_value(adjustment.upper());
    });
}
