//! Device permission lives in the shell. The engine's saved Paste preference
//! gates each held delivery; the portal's token only restores OS consent.
use crate::{
    desktop_focus::{self, Focus},
    portal::Keyboard,
    shortcut::Parent,
};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

#[derive(Default)]
pub struct Delivery {
    pub focus: Focus,
    pub enabled: Cell<bool>,
    pub keyboard: RefCell<Option<Rc<Keyboard>>>,
    profile: RefCell<Option<PathBuf>>,
    request: RefCell<Option<glib::JoinHandle<()>>>,
    pub wanted: Cell<bool>,
}

impl Delivery {
    pub fn configured(&self, saved: &ibis_core::contract::settings::SettingsResult, display: &gtk::gdk::Display) {
        self.profile.replace(
            PathBuf::from(&saved.file.path)
                .parent()
                .map(|dir| dir.join("gtk-paste-token")),
        );
        let was_enabled = self.enabled.replace(saved.preferences.paste);
        if !saved.preferences.paste {
            self.stop_paste();
            if was_enabled && let Some(path) = self.profile.borrow().as_ref() {
                let _ = std::fs::remove_file(path);
            }
        }
        // The app in front picks formats, recent citations and Zotero's
        // suggestion, so it is followed with Paste off too.
        if desktop_focus::is_wayland(display) {
            self.focus.watch_wayland();
        }
    }

    pub fn ready(&self, display: &gtk::gdk::Display) -> bool {
        self.enabled.get() && self.available(display)
    }

    pub fn available(&self, display: &gtk::gdk::Display) -> bool {
        desktop_focus::is_x11(display) || self.keyboard.borrow().is_some() || crate::hyprland::can_paste()
    }

    /// A grant an earlier run saved, which the portal honours without asking.
    pub fn saved_grant(&self) -> bool {
        self.profile.borrow().as_ref().is_some_and(|path| path.is_file())
    }

    /// Ask the portal for keyboard access, over `window` when there is one:
    /// a saved grant comes back without a dialog.
    pub fn ask(
        &self,
        display: &gtk::gdk::Display,
        window: Option<&gtk::Window>,
        finished: impl FnOnce(Option<Rc<Keyboard>>) + 'static,
    ) {
        if !desktop_focus::is_wayland(display)
            || !self.enabled.get()
            || self.ready(display)
            || self.request.borrow().is_some()
        {
            return;
        }
        let surface = match window {
            Some(window) => {
                let Some(surface) = window.surface() else { return };
                Some(surface)
            }
            None => None,
        };
        let file = self.profile.borrow().clone().map(gio::File::for_path);
        self.request.replace(Some(glib::spawn_future_local(async move {
            let parent = match surface {
                Some(surface) => Parent::export(surface).await,
                None => None,
            };
            let parent_id = parent.as_ref().map_or_else(String::new, Parent::identifier);
            let old = file.as_ref().and_then(|file| {
                let (bytes, _) = file.load_contents(gio::Cancellable::NONE).ok()?;
                (bytes.len() <= 4096)
                    .then(|| String::from_utf8(bytes.to_vec()).ok())
                    .flatten()
            });
            let result = Keyboard::start(&parent_id, old.as_deref()).await;
            if let Some(file) = file {
                if let Some((_, Some(token))) = &result {
                    let _ = file.replace_contents(
                        token.as_bytes(),
                        None,
                        false,
                        gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
                        gio::Cancellable::NONE,
                    );
                } else {
                    let _ = file.delete(gio::Cancellable::NONE);
                }
            }
            finished(result.map(|(session, _)| Rc::new(session)));
        })));
    }

    pub fn finish_request(&self, keyboard: Option<Rc<Keyboard>>) {
        self.request.take();
        self.keyboard.replace(keyboard);
    }

    /// Stop pasting; the app in front is still followed.
    pub fn stop_paste(&self) {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        self.keyboard.take();
    }

    pub fn stop(&self) {
        self.stop_paste();
        self.focus.deactivate();
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        self.stop();
    }
}
