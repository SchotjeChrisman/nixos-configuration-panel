//! The dialog in which an option without a control is given a value as Nix.
//! Set stays off until Nix has parsed the text.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;

use crate::nix_text;

const SET: &str = "set";
const CANCEL: &str = "cancel";
const PAUSE_BEFORE_CHECKING: Duration = Duration::from_millis(400);
const EDITOR_HEIGHT: i32 = 160;
const EDITOR_MARGIN: i32 = 8;
const DIALOG_WIDTH: i32 = 480;

pub fn present(
    parent: &impl IsA<gtk::Widget>,
    title: &str,
    text: &str,
    explanation: &str,
    on_set: impl Fn(String) + 'static,
) {
    let dialog = adw::AlertDialog::new(Some(title), Some(explanation));
    dialog.add_responses(&[(CANCEL, "Cancel"), (SET, "Set")]);
    dialog.set_response_appearance(SET, adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some(CANCEL));
    dialog.set_close_response(CANCEL);
    dialog.set_response_enabled(SET, false);
    dialog.set_content_width(DIALOG_WIDTH);

    let editor = gtk::TextView::new();
    editor.set_monospace(true);
    editor.set_wrap_mode(gtk::WrapMode::WordChar);
    for set_margin in [
        gtk::TextView::set_top_margin,
        gtk::TextView::set_bottom_margin,
        gtk::TextView::set_left_margin,
        gtk::TextView::set_right_margin,
    ] {
        set_margin(&editor, EDITOR_MARGIN);
    }
    editor.buffer().set_text(text);
    editor.update_property(&[gtk::accessible::Property::Label("Value as Nix")]);
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_min_content_height(EDITOR_HEIGHT);
    scrolled.set_child(Some(&editor));
    scrolled.add_css_class("card");
    let problem = gtk::Label::new(None);
    problem.set_wrap(true);
    problem.set_xalign(0.0);
    problem.add_css_class("error");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.append(&scrolled);
    content.append(&problem);
    dialog.set_extra_child(Some(&content));

    let checker = Rc::new(Checker {
        dialog: dialog.clone(),
        problem,
        round: Cell::new(0),
    });
    editor.buffer().connect_changed({
        let checker = checker.clone();
        move |buffer| checker.check_after_pause(buffer_text(buffer))
    });
    if !text.is_empty() {
        checker.check_after_pause(text.to_string());
    }
    dialog.connect_response(Some(SET), {
        let editor = editor.clone();
        move |_, _| on_set(buffer_text(&editor.buffer()))
    });
    dialog.present(Some(parent));
    dialog.set_focus(Some(&editor));
}

fn buffer_text(buffer: &gtk::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string()
}

/// Checks the text once typing pauses; only the newest check counts.
struct Checker {
    dialog: adw::AlertDialog,
    problem: gtk::Label,
    round: Cell<u64>,
}

impl Checker {
    fn check_after_pause(self: &Rc<Self>, text: String) {
        let round = self.round.get() + 1;
        self.round.set(round);
        self.dialog.set_response_enabled(SET, false);
        let checker = self.clone();
        gtk::glib::timeout_add_local_once(PAUSE_BEFORE_CHECKING, move || {
            if checker.round.get() != round {
                return;
            }
            gtk::glib::spawn_future_local(async move {
                let result = gtk::gio::spawn_blocking(move || nix_text::check(&text))
                    .await
                    .unwrap_or_else(|_| Err("The check stopped unexpectedly.".to_string()));
                if checker.round.get() != round {
                    return;
                }
                checker.dialog.set_response_enabled(SET, result.is_ok());
                checker
                    .problem
                    .set_text(result.err().as_deref().unwrap_or_default());
            });
        });
    }
}
