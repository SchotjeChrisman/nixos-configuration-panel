//! Everything beyond browsing: reading the configuration, whether options can
//! be changed, saving, and the banner that says what is needed next.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use adw::prelude::*;

use crate::applied::{self, Difference};
use crate::changes::{Changes, Entries};
use crate::configuration::{self, Configuration};
use crate::import_edit::{self, Added};
use crate::options::Group;
use crate::pages::{self, Browser};
use crate::panel_file::PanelFile;
use crate::{setup, values};

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// The configuration or the panel's file could not be found or read.
    Unavailable,
    /// The panel's folder holds no configuration yet.
    NeedsCopy,
    CannotWrite,
    NeedsImport,
    Ready,
}

pub struct Panel {
    pub browser: Browser,
    pub banner: adw::Banner,
    pub notices: adw::ToastOverlay,
    pub reading: adw::Spinner,
    /// The number of changes since the panel last applied a system, beside
    /// Changes in the sidebar.
    pub changes_count: gtk::Label,
    place: Option<(Configuration, PanelFile)>,
    is_imported: Cell<bool>,
    /// The panel's entries in the system the next boot starts, when it holds them.
    applied: RefCell<Option<Entries>>,
}

impl Panel {
    pub fn new(root: Rc<Group>) -> Rc<Panel> {
        let cached = values::cached().unwrap_or_default();
        let notices = adw::ToastOverlay::new();
        let (place, saved) = match find_place() {
            Ok((configuration, file, saved)) => {
                if let Err(problem) = file.update_module() {
                    show_problem(&notices, "Could not update the panel's module", problem);
                }
                (Some((configuration, file)), saved)
            }
            Err(problem) => {
                show_problem(&notices, "Could not find the configuration", problem);
                (None, Default::default())
            }
        };
        let applied = applied::load().unwrap_or_else(|problem| {
            show_problem(&notices, "Could not read what was applied before", problem);
            None
        });
        Rc::new_cyclic(|panel: &std::rc::Weak<Panel>| Panel {
            browser: Browser {
                root,
                values: Rc::new(RefCell::new(cached.values)),
                changes: Rc::new(RefCell::new(Changes::new(saved))),
                can_edit: Rc::new(Cell::new(false)),
                on_change: Rc::new({
                    let panel = panel.clone();
                    move || {
                        if let Some(panel) = panel.upgrade() {
                            panel.show_state();
                        }
                    }
                }),
                navigation: adw::NavigationView::new(),
                sidebar: adw::Sidebar::new(),
            },
            banner: adw::Banner::builder().use_markup(false).build(),
            notices,
            reading: adw::Spinner::new(),
            changes_count: gtk::Label::builder()
                .css_classes(["dim-label", "numeric"])
                .build(),
            place,
            is_imported: Cell::new(cached.is_imported),
            applied: RefCell::new(applied),
        })
    }

    /// Shows the state and starts reading the configuration.
    pub fn start(self: &Rc<Panel>) {
        self.banner.connect_button_clicked({
            let panel = Rc::downgrade(self);
            move |_| {
                if let Some(panel) = panel.upgrade() {
                    panel.act_on_banner();
                }
            }
        });
        self.show_state();
        self.read_values();
    }

    fn state(&self) -> State {
        let Some((configuration, _)) = &self.place else {
            return State::Unavailable;
        };
        if !setup::holds_configuration(&configuration.folder) {
            State::NeedsCopy
        } else if !can_write(&configuration.folder) {
            State::CannotWrite
        } else if !self.is_imported.get() {
            State::NeedsImport
        } else {
            State::Ready
        }
    }

    /// Turns the controls on or off and says in the banner what is needed next.
    fn show_state(&self) {
        let state = self.state();
        let can_edit = state == State::Ready;
        if self.browser.can_edit.replace(can_edit) != can_edit {
            pages::show_new_values(&self.browser);
        }
        let folder = self.folder().display().to_string();
        let unsaved = self.browser.changes.borrow().unsaved_count();
        let (title, button) = match state {
            State::Unavailable => (String::new(), None),
            State::Ready if unsaved == 0 => (String::new(), None),
            State::NeedsCopy => (
                format!("{folder} holds no configuration yet"),
                Some("Copy Configuration…"),
            ),
            State::CannotWrite => (
                format!("Options cannot be changed: you cannot write to {folder}"),
                None,
            ),
            State::NeedsImport => (
                "Import the panel's file to change options".to_string(),
                Some("Show How"),
            ),
            State::Ready if unsaved == 1 => ("1 unsaved change".to_string(), Some("Save")),
            State::Ready => (format!("{unsaved} unsaved changes"), Some("Save")),
        };
        self.banner.set_title(&title);
        self.banner.set_button_label(button);
        self.banner.set_revealed(!title.is_empty());
        let count = self.differences().len();
        self.changes_count.set_label(&count.to_string());
        self.changes_count.set_visible(count > 0);
    }

    pub fn configuration(&self) -> Option<&Configuration> {
        self.place
            .as_ref()
            .map(|(configuration, _)| configuration)
            .filter(|configuration| setup::holds_configuration(&configuration.folder))
    }

    /// The panel's entries with the unsaved changes in them.
    pub fn entries(&self) -> Entries {
        self.browser.changes.borrow().to_save()
    }

    pub fn differences(&self) -> Vec<Difference> {
        let applied = self.applied.borrow().clone().unwrap_or_default();
        applied::differences(&applied, &self.entries())
    }

    /// Called once another system is active or set for the next boot.
    pub fn read_applied(&self) {
        match applied::load() {
            Ok(applied) => *self.applied.borrow_mut() = applied,
            Err(problem) => show_problem(&self.notices, "Could not read what was applied", problem),
        }
        self.show_state();
    }

    /// Whether the system the next boot starts says what the panel set in it,
    /// which Discard needs.
    pub fn knows_applied(&self) -> bool {
        self.applied.borrow().is_some()
    }

    /// Puts the panel's entries back as they are in the system applied last.
    /// Returns whether they were saved.
    pub fn return_to_applied(self: &Rc<Panel>) -> bool {
        let Some((_, file)) = &self.place else {
            return false;
        };
        let Some(applied) = self.applied.borrow().clone() else {
            return false;
        };
        if let Err(error) = file.save(&applied) {
            show_problem(&self.notices, "Could not discard the changes", error);
            return false;
        }
        *self.browser.changes.borrow_mut() = Changes::new(applied);
        pages::show_new_values(&self.browser);
        self.show_state();
        self.read_values();
        true
    }

    fn act_on_banner(self: &Rc<Panel>) {
        match self.state() {
            State::NeedsCopy => self.offer_copy(),
            State::NeedsImport => self.show_import_line(),
            State::Ready => {
                self.save();
            }
            State::Unavailable | State::CannotWrite => {}
        }
    }

    fn folder(&self) -> &Path {
        self.place
            .as_ref()
            .map_or(Path::new(""), |(configuration, _)| &configuration.folder)
    }

    /// Shows values as soon as Nix has read them. Until then the rows show the
    /// values kept from the last run, or the defaults on a first run.
    fn read_values(self: &Rc<Panel>) {
        let Some((configuration, _)) = &self.place else {
            return self.reading.set_visible(false);
        };
        if !setup::holds_configuration(&configuration.folder) {
            return self.reading.set_visible(false);
        }
        self.reading.set_visible(true);
        let configuration = configuration.clone();
        let panel = self.clone();
        gtk::glib::spawn_future_local(async move {
            let result = gtk::gio::spawn_blocking(move || values::read(&configuration))
                .await
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            panel.reading.set_visible(false);
            let problem = "Could not read the configuration";
            let json = match result {
                Ok(json) => json,
                Err(error) => return show_problem(&panel.notices, problem, error),
            };
            let reading = match values::parse(&json) {
                Ok(reading) => reading,
                Err(error) => return show_problem(&panel.notices, problem, error.to_string()),
            };
            *panel.browser.values.borrow_mut() = reading.values;
            panel.is_imported.set(reading.is_imported);
            pages::show_new_values(&panel.browser);
            panel.show_state();
            if let Err(error) = values::remember(&json) {
                eprintln!("Could not keep the values for the next run: {error}");
            }
        });
    }

    /// Writes the panel's file, then reads the configuration again so the rows
    /// show what it now sets. Returns whether it was saved.
    pub fn save(self: &Rc<Panel>) -> bool {
        let Some((_, file)) = &self.place else {
            return false;
        };
        let entries = self.browser.changes.borrow().to_save();
        if let Err(error) = file.save(&entries) {
            show_problem(&self.notices, "Could not save the changes", error);
            return false;
        }
        self.browser.changes.borrow_mut().mark_saved(entries);
        self.notices.add_toast(adw::Toast::new(
            "Saved. Build them on the Changes page to use them.",
        ));
        self.show_state();
        self.read_values();
        true
    }

    pub fn unsaved_count(&self) -> usize {
        self.browser.changes.borrow().unsaved_count()
    }

    pub fn discard(&self) {
        self.browser.changes.borrow_mut().discard();
    }

    fn offer_copy(self: &Rc<Panel>) {
        let folder = self.folder().display().to_string();
        let dialog = adw::AlertDialog::new(Some("Copy the configuration?"), None);
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("choose", "Choose Folder…");
        let source = setup::suggested_source();
        match &source {
            Some(source) => {
                dialog.set_body(&format!(
                    "The panel reads and changes the configuration in {folder}. Copy {} into \
                     it{}?\n\nThe system is built from the copy only once it is rebuilt from \
                     {folder}.",
                    source.display(),
                    if source.join(".git").exists() {
                        ", git history included"
                    } else {
                        ""
                    }
                ));
                dialog.add_response("copy", "Copy");
                dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
                dialog.set_default_response(Some("copy"));
            }
            None => dialog.set_body(&format!(
                "The panel reads and changes the configuration in {folder}, which is empty. \
                 Choose the folder of the configuration to copy into it."
            )),
        }
        dialog.connect_response(None, {
            let panel = self.clone();
            move |_, response| match (response, &source) {
                ("copy", Some(source)) => panel.copy_from(source.clone()),
                ("choose", _) => panel.choose_source(),
                _ => {}
            }
        });
        dialog.present(Some(&self.notices));
    }

    fn choose_source(self: &Rc<Panel>) {
        let window = self.notices.root().and_downcast::<gtk::Window>();
        let panel = self.clone();
        gtk::glib::spawn_future_local(async move {
            let chooser = gtk::FileDialog::new();
            chooser.set_title("Configuration to Copy");
            // Cancelling the chooser is an error too, and needs nothing done.
            if let Ok(Some(source)) = chooser
                .select_folder_future(window.as_ref())
                .await
                .map(|folder| folder.path())
            {
                panel.copy_from(source);
            }
        });
    }

    fn copy_from(self: &Rc<Panel>, source: std::path::PathBuf) {
        let target = self.folder().to_path_buf();
        let panel = self.clone();
        gtk::glib::spawn_future_local(async move {
            let copied = gtk::gio::spawn_blocking(move || setup::copy(&source, &target))
                .await
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            match copied {
                Ok(()) if setup::holds_configuration(panel.folder()) => {
                    panel.show_state();
                    panel.read_values();
                }
                Ok(()) => show_problem(
                    &panel.notices,
                    "Nothing to read in the copy",
                    "The folder copied holds neither flake.nix nor configuration.nix.".to_string(),
                ),
                Err(error) => {
                    show_problem(&panel.notices, "Could not copy the configuration", error)
                }
            }
        });
    }

    /// The module to import must exist first: a configuration that imports a
    /// missing file does not evaluate.
    fn show_import_line(self: &Rc<Panel>) {
        let Some((configuration, file)) = &self.place else {
            return;
        };
        if !configuration.folder.join(file.module()).exists()
            && let Err(error) = file.save(&self.browser.changes.borrow().to_save())
        {
            return show_problem(&self.notices, "Could not write the panel's file", error);
        }
        let line = format!("imports = [ ./{} ];", file.module());
        let folder = configuration.folder.display();
        let host = &configuration.host;
        let rebuild = if configuration.folder.join("flake.nix").exists() {
            format!("sudo nixos-rebuild switch --flake {folder}#{host}")
        } else {
            format!("sudo nixos-rebuild switch -I nixos-config={folder}/configuration.nix")
        };
        let dialog = adw::AlertDialog::new(
            Some("Import the panel's file"),
            Some(&format!(
                "Add this line to the configuration of {host}, then press Check Again. The path \
                 is from the top of {folder}; from a file in a subfolder, start it with ../ once \
                 for each folder up.\n\nSaved changes take effect when the system is rebuilt \
                 from {folder}:\n{rebuild}"
            )),
        );
        let shown_line = gtk::Label::builder()
            .label(&line)
            .selectable(true)
            .wrap(true)
            .css_classes(["monospace"])
            .build();
        dialog.set_extra_child(Some(&shown_line));
        dialog.add_response("close", "Close");
        dialog.add_response("copy", "Copy Line");
        if configuration.folder.join("configuration.nix").exists() {
            dialog.add_response("add", "Add It for Me");
        }
        dialog.add_response("check", "Check Again");
        dialog.set_response_appearance("check", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("check"));
        dialog.connect_response(None, {
            let panel = self.clone();
            move |_, response| match response {
                "copy" => panel.notices.clipboard().set_text(&line),
                "add" => panel.add_import_line(),
                "check" => panel.read_values(),
                _ => {}
            }
        });
        dialog.present(Some(&self.notices));
    }

    /// Off the main thread: the edit asks Nix to parse the result.
    fn add_import_line(self: &Rc<Panel>) {
        let Some((configuration, file)) = &self.place else {
            return;
        };
        let folder = configuration.folder.clone();
        let host = configuration.host.clone();
        let import = format!("./{}", file.module());
        let panel = self.clone();
        gtk::glib::spawn_future_local(async move {
            let added = gtk::gio::spawn_blocking(move || {
                import_edit::add_to_configuration(&folder, &import)
            })
            .await
            .unwrap_or_else(|_| Err("The edit stopped unexpectedly.".to_string()));
            match added {
                Ok(Added::Text(_)) => panel.read_values(),
                Ok(Added::AlreadyThere) => show_problem(
                    &panel.notices,
                    "The line is in configuration.nix already",
                    format!(
                        "The configuration built for {host} does not read configuration.nix; add \
                         the line to the file it does read."
                    ),
                ),
                Err(problem) => show_problem(&panel.notices, "Could not add the line", problem),
            }
        });
    }
}

/// The configuration, the panel's file in it, and the entries that file holds.
/// Without those entries a save would drop them, so editing waits for them.
fn find_place() -> Result<(Configuration, PanelFile, crate::changes::Entries), String> {
    let configuration = configuration::find()?;
    let file = PanelFile::new(&configuration.folder, &configuration.host)?;
    let saved = file.load()?;
    Ok((configuration, file, saved))
}

fn can_write(folder: &Path) -> bool {
    const CAN_WRITE: &str = "access::can-write";
    gtk::gio::File::for_path(folder)
        .query_info(
            CAN_WRITE,
            gtk::gio::FileQueryInfoFlags::NONE,
            gtk::gio::Cancellable::NONE,
        )
        .is_ok_and(|info| info.boolean(CAN_WRITE))
}

/// Stays until dismissed, with the full message behind Details.
pub fn show_problem(notices: &adw::ToastOverlay, title: &str, problem: String) {
    let notice = adw::Toast::new(title);
    notice.set_timeout(0);
    notice.set_button_label(Some("Details"));
    notice.connect_button_clicked({
        let notices = notices.clone();
        let title = title.to_string();
        move |_| {
            let dialog = adw::AlertDialog::new(Some(&title), Some(&problem));
            dialog.add_response("close", "Close");
            dialog.present(Some(&notices));
        }
    });
    notices.add_toast(notice);
}
