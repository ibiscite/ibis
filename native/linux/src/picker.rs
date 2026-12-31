//! The window owns GTK, the text being composed, and the last scene it drew.
mod app;
mod citation;
mod connection;
mod crash;
mod drag;
mod key_presses;
mod library;
mod page_photo;
mod panels;
mod peek;
mod placement;
mod preferences;
mod quick_look;
mod reply;
pub(crate) mod rows;
mod speech;
mod tasks;
#[cfg(test)]
mod tests;
mod window;

use crate::compositor::Compositor;
use crate::engine::{Process, Reply, Row, Stream, Turn, row_date};
use crate::layout_tokens::design;
use crate::{
    about, application_id, citation_content, delivery, desktop_focus, engine, google_docs, hyprland, ibis_window,
    icons, keys, kwin, layout_tokens, open_link, preview_client, preview_window, settings, shortcut, system_search,
    tray, word, word_with,
};
use adw::prelude::*;
pub(crate) use app::{PickerApplication, is_picker_scheme};
use connection::Message;
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::ItemRef;
use ibis_core::contract::citation::{DisplayTree, Script};
use ibis_core::contract::diagnostics::ShellFacts;
use ibis_core::contract::events::Event;
use ibis_core::contract::home::{HomeLibraryListId, HomeSection};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryId, PasteUncertainty, PickerAnnouncement, PickerForm,
    PickerLibraryCondition, PickerOpenResult, PickerReaderPage, PickerResultAnnouncement, TrayLibraryCommand,
};
use ibis_core::contract::picking::*;
use ibis_core::contract::settings::{
    Accent, Appearance, Density, PickerSize, Preference, PreferenceValue, SearchIcon, SettingsChangeRequest as Change,
    SettingsResult, TextSize,
};
use ibis_core::destination::{CopyReason, PASTE_DEADLINE_MS};
use ibis_engine::settings::declaration::{self, Declaration, Platform};
use ibis_engine::{catalogue, keys::Binding};
use ibis_native::shortcut_portal::{self, Failure};
use reply::{bar, clear, column, heading, label};
use rows::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct PickerWindow {
    window: adw::ApplicationWindow,
    picker: Rc<Picker>,
}

impl PickerWindow {
    fn show_window(&self, token: Option<&str>) {
        if let Some(token) = token {
            self.window.set_startup_id(token);
        }
        gtk::prelude::GtkWindowExt::set_focus(&self.window, Some(&self.picker.search));
        self.picker.fit_frame();
        self.window.present();
        self.picker.search.grab_focus();
    }

    fn set_shortcut_status(&self, status: Option<&str>) {
        if let Some(settings) = self.picker.settings.get() {
            settings.set_shortcut(status);
        }
    }
}

/// A system window is open for the picker, which stays until this is dropped.
struct Outside(std::rc::Weak<Picker>);

impl Outside {
    fn new(picker: &Rc<Picker>) -> Self {
        picker.outside.set(picker.outside.get() + 1);
        Self(Rc::downgrade(picker))
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        if let Some(picker) = self.0.upgrade() {
            picker.outside.set(picker.outside.get().saturating_sub(1));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Drawn {
    // Opening and scene numbers can both be reused after an engine restart.
    connection: Option<u64>,
    opening: u64,
    scene: u64,
    clipboard: u64,
}

impl Drawn {
    fn new(scene: &PickerScene, picker: &Picker) -> Self {
        Self {
            connection: picker.process.borrow().as_ref().map(Process::id),
            opening: scene.opening,
            scene: scene.number,
            clipboard: picker.press_guard(),
        }
    }

    fn press(self, what: PickerTouch) -> PickerPress {
        PickerPress {
            opening: self.opening,
            scene: self.scene,
            clipboard_guard: Some(self.clipboard),
            what,
        }
    }
}

type FirstOpen = Box<dyn FnOnce(bool)>;

struct PendingSpeech {
    query: String,
    results: PickerResultAnnouncement,
    timer: glib::SourceId,
}

struct Picker {
    search: gtk::Entry,
    filter: gtk::Entry,
    fields: gtk::Stack,
    composing: Cell<bool>,
    assigning: Cell<bool>,
    typed: Cell<u64>,
    assigned: RefCell<HashSet<u64>>,
    opening: Cell<Option<u64>>,
    scene: RefCell<Option<Arc<PickerScene>>>,
    menu_return: RefCell<Option<key_presses::MenuReturn>>,
    /// A Commands shortcut pressed while the last opening is still on screen.
    commands_on_open: Cell<Option<(gdk::Key, gdk::ModifierType)>>,
    /// The opening and time of a key that opens a menu whose scene is still on its way.
    menu_coming: Cell<Option<(u64, Instant)>>,
    held: RefCell<HashSet<u32>>,
    numbering: Cell<bool>,
    results: gtk::ListBox,
    above: gtk::Box,
    list: gtk::ScrolledWindow,
    panel: gtk::ScrolledWindow,
    format_page: gtk::Box,
    detail_origin: RefCell<Option<panels::DetailOrigin>>,
    paper: gtk::ScrolledWindow,
    shelf_home: gtk::Box,
    shelf_expanded: Cell<bool>,
    notice: gtk::Box,
    footer: gtk::Box,
    status: gtk::Label,
    pending_speech: RefCell<Option<PendingSpeech>>,
    row_menu_open: Cell<bool>,
    frame: Cell<Option<(i32, i32)>>,
    fitting: Cell<bool>,
    list_layout: Cell<(i32, i32)>,
    /// The rows below the first ones are still being added.
    filling: Cell<bool>,
    search_icon: Cell<SearchIcon>,
    picker_size: Cell<PickerSize>,
    placement: placement::Placement,
    row_style: Cell<(bool, Density)>,
    outside: Cell<u32>,
    delivery: delivery::Delivery,
    clipboard_changes: Rc<Cell<u64>>,
    escapes: Cell<u64>,
    tasks: RefCell<HashSet<DeliveryId>>,
    report: Option<crash::Report>,
    share: OnceCell<Box<dyn Fn(Vec<ItemRef>)>>,
    pending_drag: RefCell<Option<(String, gtk::GestureDrag)>>,
    active_drag: glib::WeakRef<gdk::Drag>,
    quick_look: glib::WeakRef<adw::Dialog>,
    screen_on_open: Cell<bool>,
    clue: RefCell<Option<Box<desktop_focus::ClueSource>>>,
    reading_clue: RefCell<Option<glib::JoinHandle<()>>>,
    reader_page: RefCell<Option<Box<PickerReaderPage>>>,
    process: RefCell<Option<Process>>,
    sender: RefCell<Option<tokio::sync::mpsc::UnboundedSender<connection::Queued>>>,
    closed: Cell<bool>,
    file: RefCell<Option<String>>,
    library_file: RefCell<Option<String>>,
    library_extensions: RefCell<Vec<String>>,
    offering_sources: Cell<bool>,
    choose: Cell<Option<PickerChoose>>,
    editor: RefCell<Option<String>>,
    writer_token: RefCell<Option<String>>,
    can_suggest_manuscript: Cell<bool>,
    declaration: OnceCell<Rc<Declaration>>,
    settings: OnceCell<Rc<settings::Settings>>,
    welcome: OnceCell<Rc<settings::Welcome>>,
    first_open: RefCell<Option<FirstOpen>>,
    undo_offered: Cell<u64>,
    told_newer_settings: Cell<Option<ibis_core::contract::Fingerprint>>,
    forms: RefCell<Vec<PickerForm>>,
}

/// The desktop's title bar buttons without Minimize and Maximize.
fn only_close(layout: &str) -> &'static str {
    let left = layout.split(':').next().unwrap_or_default();
    if left.split(',').any(|button| button == "close") {
        "close:"
    } else {
        ":close"
    }
}

impl Picker {
    fn drawn(&self) -> Option<Drawn> {
        self.scene.borrow().as_deref().map(|scene| Drawn::new(scene, self))
    }

    fn close(&self) {
        self.closed.set(true);
        self.hide();
        self.delivery.stop();
        self.sender.take();
        self.process.take();
    }

    fn cancel_menu_input(&self) {
        self.commands_on_open.take();
        self.menu_return.take();
        // Retire the timeout that would otherwise insert this menu's text into a later search.
        if self.menu_coming.take().is_some() {
            self.fields.set_visible_child(&self.search);
        }
    }

    fn hide(&self) {
        self.screen_on_open.set(false);
        self.cancel_menu_input();
        self.close_quick_look();
        self.cancel_drag();
        self.reader_page.take();
        self.cancel_clue();
        self.placement.cancel();
        self.cancel_speech();
        self.held.borrow_mut().clear();
        self.hold_numbers(false);
        self.offering_sources.set(false);
    }

    fn step_aside(&self, window: &impl IsA<gtk::Widget>) {
        self.hide();
        window.set_visible(false);
    }

    fn failed(&self) {
        self.set_status(&word("picker-native-request-failed"));
    }
}
