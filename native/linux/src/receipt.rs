//! A delivery's receipt in the picker's action row: a mark and one line beside
//! Copy for a few seconds. It takes the row's free space, so it never covers the
//! list as a toast would in a frame this small, and nothing else moves.
use crate::layout_tokens::design;
use adw::prelude::*;
use gtk::{glib, pango};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How long a receipt stays, as the Mac's copy pill. Screen readers hear it at once.
const SHOWN: Duration = Duration::from_secs(3);

pub struct Receipt {
    pub line: gtk::Revealer,
    mark: gtk::Image,
    text: gtk::Label,
    shown: Rc<Cell<u64>>,
}

impl Receipt {
    pub fn new() -> Self {
        let mark = gtk::Image::from_icon_name("object-select-symbolic");
        mark.set_accessible_role(gtk::AccessibleRole::Presentation);
        let text = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::End)
            .xalign(1.0)
            .css_classes(["dim-label"])
            .build();
        let content = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .halign(gtk::Align::End)
            .build();
        content.append(&mark);
        content.append(&text);
        let line = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(200)
            .child(&content)
            .build();
        Self {
            line,
            mark,
            text,
            shown: Rc::default(),
        }
    }

    /// Shows `text` with a check when `done`, a warning otherwise, and says it once.
    /// A put-away picker shows nothing: the system notification carries that receipt,
    /// and an old receipt never greets the next opening.
    pub fn show(&self, text: &str, done: bool) {
        if !self.line.is_mapped() {
            return;
        }
        self.mark.set_icon_name(Some(if done {
            "object-select-symbolic"
        } else {
            "dialog-warning-symbolic"
        }));
        for (class, on) in [("success", done), ("warning", !done)] {
            if on {
                self.mark.add_css_class(class);
            } else {
                self.mark.remove_css_class(class);
            }
        }
        self.text.set_text(text);
        self.text.set_tooltip_text(Some(text));
        self.line.set_reveal_child(true);
        self.line.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
        let shown = self.shown.get().wrapping_add(1);
        self.shown.set(shown);
        let line = self.line.downgrade();
        let current = Rc::clone(&self.shown);
        glib::timeout_add_local_once(SHOWN, move || {
            if current.get() == shown
                && let Some(line) = line.upgrade()
            {
                line.set_reveal_child(false);
            }
        });
    }
}
