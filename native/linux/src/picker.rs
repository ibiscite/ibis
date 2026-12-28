//! The picker window: its state, and how it starts, hides and closes.

mod app;
mod citation;
mod commands;
mod key_presses;
mod library;
mod notices;
mod page_photo;
mod peek;
mod placement;
mod preferences;
mod reply;
pub(crate) mod rows;
mod speech;
mod turns;
mod window;

use crate::compositor::Compositor;
use crate::engine::{Preview, Process, Reply, Row, Stream, Turn, action, row_date};
use crate::layout_tokens::design;
#[cfg(test)]
use crate::preview_options;
use crate::receipt::Receipt;
use crate::{
    about, application_id, citation_content, delivery, desktop_focus, details, drops, engine, format, google_docs,
    hyprland, ibis_window, icons, keys, kwin, layout_tokens, name_menu_items, notify, open_link, preview_client,
    preview_window, quick_look, screen_text, settings, shortcut, suggestion, system_search, timing_end, timing_start,
    tray, verification, word, word_with,
};
use adw::prelude::*;
pub(crate) use app::{PickerApplication, is_picker_scheme};
use gtk::{gdk, gio, glib, pango};
use ibis_core::contract::citation::{DisplayTree, Script};
use ibis_core::contract::diagnostics::ShellFacts;
use ibis_core::contract::home::{HomeLibraryListId, HomeSection};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryId, DeliveryVariant, NoticeFeedback, NoticePrompt, PasteUncertainty,
    PickerAction, PickerActionId, PickerAdditionReview, PickerAnnouncement, PickerDelivery,
    PickerDeliveryReceiptRequest, PickerDetailControl, PickerDragRequest, PickerEditTarget, PickerEffect,
    PickerEmptyKind, PickerEnterAction, PickerEntry, PickerEscapeStep, PickerFilter, PickerForm, PickerFormsRequest,
    PickerIntent, PickerLibraryCondition, PickerLocator, PickerNotice, PickerNoticeKind, PickerOpenResult,
    PickerPalette, PickerPeek, PickerPeekRequest, PickerPracticeRequest, PickerResultAnnouncement, PickerRowAction,
    PickerRowMenu, PickerScopeSuggestion, PickerSection, PickerSectionKind, PickerShelf, PickerState, PickerStayRule,
    PickerSuggestionKind, TrayLibraryCommand,
};
use ibis_core::contract::settings::{
    Accent, Appearance, Density, PickerSize, Preference, PreferenceValue, SearchIcon, SettingsChangeRequest as Change,
    SettingsResult, TextSize,
};
use ibis_core::contract::system_actions::RecentAction;
use ibis_core::contract::{ErrorReason, ItemRef};
use ibis_core::destination::{CopyReason, PASTE_DEADLINE_MS};
use ibis_engine::settings::declaration::{self, Declaration, Platform};
use ibis_engine::{catalogue, keys::Binding};
use ibis_native::paste::untouched_since_press;
use ibis_native::shortcut_portal::{Event, Failure};
use rows::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::rc::Rc;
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
        self.picker.shortcut_status.set_text(status.unwrap_or_default());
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

#[derive(Clone, Copy)]
struct Press {
    id: u64,
    clipboard: u64,
    search: u64,
    started: Option<Instant>,
}

#[derive(Default)]
struct Presses {
    serial: Cell<u64>,
    pending: Cell<Option<Press>>,
}

impl Presses {
    fn copies(action: PickerRowAction) -> bool {
        use PickerRowAction::*;
        matches!(
            action,
            CopyCitation
                | CopyEntry
                | CopyKey
                | CopyDoi
                | CopyBibtex
                | CopyRis
                | CopyCslJson
                | CopyLink
                | CopyAtTimestamp
                | CopyAiQuestion
                | CopySelection
                | CopyPdfPath
        )
    }

    fn begin(&self, clipboard: u64, search: u64) -> Press {
        let id = self.serial.get().wrapping_add(1);
        self.serial.set(id);
        let press = Press {
            id,
            clipboard,
            search,
            started: timing_start(),
        };
        self.pending.set(Some(press));
        press
    }

    fn cancel(&self) {
        self.serial.set(self.serial.get().wrapping_add(1));
        self.pending.set(None);
    }

    fn deactivated(&self, own_window: bool, visible: bool) {
        if visible && !own_window {
            self.cancel();
        }
    }

    fn answer(&self, id: u64) -> Option<Press> {
        let press = self.pending.get().filter(|press| press.id == id)?;
        self.pending.set(None);
        Some(press)
    }

    fn current(&self, press: Press, clipboard: Option<u64>) -> bool {
        self.serial.get() == press.id
            && clipboard.is_none_or(|count| untouched_since_press(Some(press.clipboard), Some(count)))
    }
}

enum Input {
    Ask(Turn),
    /// A summon of the open window: opens again on the same connection.
    Open(Option<String>),
    Reload,
    /// Undo switched the library back.
    ReopenLibrary,
    LibraryChanged(Box<PickerOpenResult>),
    Worker(Box<ibis_core::contract::events::Change>),
    CopyRecent(Press, RecentAction),
    RecordUse(Option<PickerActionId>, bool),
    Command(PickerActionId),
    Edit(PickerIntent),
    EditReference {
        target: PickerEditTarget,
        in_context: bool,
    },
    StartPractice,
    /// Welcome's Try it page: practice over sample papers, whatever the picker shows.
    WelcomePractice,
    ShowRowMenu {
        expected: Option<ItemRef>,
        input: u64,
    },
    FormatMenu,
    FormatPreview,
    WhyFormat,
    /// The engine's formatted citation and entry for the reference Peek shows.
    Peek(ItemRef, u64),
    PreviewTurn(
        u64,
        &'static str,
        serde_json::Value,
        tokio::sync::oneshot::Sender<preview_client::Result>,
    ),
    /// Copy the diagnostics report, as the Mac's Help menu does, with whether the shortcut is live.
    Diagnostics(bool),
    CopyOnlineResult,
    Press(Press, PickerIntent),
    /// The engine answered a press with a delivery.
    Deliver(Press, Box<PickerDelivery>),
}

type FirstOpen = Box<dyn FnOnce(bool)>;

struct PendingSpeech {
    query: String,
    results: PickerResultAnnouncement,
    timer: glib::SourceId,
}

pub(crate) struct Picker {
    search: gtk::Entry,
    search_icon: Cell<SearchIcon>,
    format_mark: gtk::Label,
    search_prompt: RefCell<Option<String>>,
    /// Small tools beside an empty Search.
    clipboard_tool: gtk::Button,
    search_tools: [(PickerActionId, gtk::Button); 2],
    reading_screen: Cell<bool>,
    escape_steps: RefCell<Vec<PickerEscapeStep>>,
    stay_rules: RefCell<Vec<PickerStayRule>>,
    escape_held: Cell<bool>,
    /// The pin and size on the engine's latest screen.
    keep_open: Cell<bool>,
    copy_confirmation: RefCell<Option<String>>,
    screen_size: Cell<Option<PickerSize>>,
    /// A dialog of another process (the file chooser portal) is open over the picker.
    outside: Cell<u32>,
    /// The one suggestion row above the results.
    suggestion: suggestion::SuggestionRow,
    results: gtk::ListBox,
    preview: gtk::Label,
    left_out: gtk::Label,
    lookup_line: gtk::Label,
    lookup_sends: RefCell<Option<String>>,
    /// "N References" under the citation once it holds more than one.
    reference_count: gtk::Label,
    details_button: gtk::Button,
    /// The shelf's disclosure: down at rest, up while its references show.
    shelf_chevron: gtk::Image,
    /// Results, or the citation's references opened in their place.
    result_stack: gtk::Stack,
    /// The opened citation: the shelf on top, its references or editor below, as on the Mac.
    details_page: gtk::Box,
    /// The reference whose editor is open.
    details_item: RefCell<Option<ItemRef>>,
    details_header: gtk::Box,
    order_status: gtk::Label,
    order_button: gtk::Button,
    /// The citation's own commands, as the engine lists them.
    citation_options: gtk::MenuButton,
    citation_menu: gio::Menu,
    citation_commands: RefCell<Vec<(PickerActionId, String, Option<bool>)>>,
    details_selection: Cell<usize>,
    /// Where the shelf rests while closed: after the notice line.
    shelf_home: gtk::Box,
    details_open: RefCell<Option<gtk::Widget>>,
    details_popover: RefCell<Option<gtk::Popover>>,
    /// The open citation lists its references, so the list follows each change.
    references_shown: Cell<bool>,
    shelf: RefCell<Option<PickerShelf>>,
    /// Peek shares the results area and leaves keyboard focus in Search.
    peek_pane: gtk::ScrolledWindow,
    peek: RefCell<Option<ItemRef>>,
    peek_enabled: Cell<bool>,
    peek_target: RefCell<Option<Row>>,
    /// The state revision Peek last asked the engine about.
    peek_revision: Cell<Option<u64>>,
    /// The part of the Peek card the engine fills: the citation and its entry.
    peek_section: RefCell<Option<(gtk::Box, gtk::Box)>>,
    revision: Cell<u64>,
    /// The saved text size, which the size keys step from.
    text_size: Cell<TextSize>,
    entries: RefCell<Vec<PickerEntry>>,
    details_tab_order: RefCell<Vec<PickerDetailControl>>,
    locators: RefCell<Vec<PickerLocator>>,
    forms: RefCell<Vec<PickerForm>>,
    offered_forms: RefCell<Vec<ibis_core::contract::CitationForm>>,
    section_heads: RefCell<Vec<SectionHead>>,
    /// The rows drawn with the citation's check, with their locators.
    marked: RefCell<Vec<(ItemRef, Option<String>)>>,
    pending_speech: RefCell<Option<PendingSpeech>>,
    action_keys: RefCell<Vec<(PickerActionId, Vec<Binding>)>>,
    applying_query: Cell<bool>,
    /// The selected text last used as the query, so a selection left behind is used once.
    used_selection: RefCell<Option<String>>,
    /// An input method, such as Japanese or Chinese, is composing text not committed yet.
    composing: Cell<bool>,
    practice: Cell<bool>,
    welcome_practice: Cell<bool>,
    /// Try Sample References, the empty list's primary action.
    sample_button: gtk::Button,
    empty_others: [gtk::Button; 2],
    empty_other_actions: [RefCell<Option<PickerAction>>; 2],
    empty_icon: gtk::Image,
    empty_card: gtk::Box,
    empty_actions: adw::WrapBox,
    /// The settings change Undo was last offered for.
    undo_offered: Cell<u64>,
    /// The library button finds a missing file rather than choosing another.
    locating: Cell<bool>,
    /// The chosen library's file, for Locate and Open Library.
    library_file: RefCell<Option<String>>,
    /// Practice Citation, the bar's action while practising.
    practice_button: gtk::Button,
    practice_status: gtk::Label,
    practice_can_complete: Cell<bool>,
    repeat_reference: RefCell<Option<String>>,
    delivery: delivery::Delivery,
    /// Return pastes, so Copy is worth a button of its own.
    pastes: Cell<bool>,
    copy_keys: RefCell<Vec<Binding>>,
    /// The engine's Tab-to-add key, present only while it adds.
    add_key: RefCell<Option<Binding>>,
    /// The selection in the search field is one Ibis made, not the person's.
    seeded: Cell<bool>,
    /// The key whose press ran a command. GTK reports a held key as new presses.
    held_key: Cell<Option<u32>>,
    /// Backspace is held since there was text to delete, so it removes no reference.
    deleting: Cell<bool>,
    status: gtk::Label,
    /// The notice's one fix and its Dismiss, as on the Mac.
    notice_icon: gtk::Image,
    copy_links: gtk::Box,
    notice_fix: gtk::Button,
    /// Where a reference found online can be saved, while no review is up.
    places: adw::WrapBox,
    notice_dismiss: gtk::Button,
    /// Shown while Keep Window Open is on, as the Mac's pin; pressing it lets the picker hide again.
    pin: gtk::ToggleButton,
    notice: RefCell<Option<PickerNotice>>,
    notice_timer: RefCell<Option<glib::SourceId>>,
    notice_paused: Cell<Option<u64>>,
    notice_hovered: Cell<bool>,
    notice_focused: Cell<bool>,
    empty_title: gtk::Label,
    empty_detail: gtk::Label,
    scopes: gtk::Box,
    /// The search's finished filters, each a button that takes it away.
    filters: adw::WrapBox,
    check_document: gtk::Button,
    document_path: RefCell<Option<String>>,
    document_extensions: RefCell<Vec<String>>,
    hint: gtk::Label,
    commands: gtk::Button,
    footer: adw::WrapBox,
    footer_shown: Cell<bool>,
    add_reference: gtk::Button,
    details_copy: gtk::Button,
    copy: gtk::Button,
    format: Rc<format::Selector>,
    choose_library: gtk::Button,
    /// Last opening request, independent of manual resizing and the query.
    frame: Cell<Option<(i32, i32)>>,
    /// Space for rows and total list height at the last allocation.
    list_layout: Cell<(i32, i32)>,
    /// One pass after GTK allocates the rows.
    fitting: Cell<bool>,
    /// A delivery's receipt, in the action row beside Copy for a few seconds.
    receipt: Receipt,
    shortcut_status: gtk::Label,
    declaration: OnceCell<Rc<Declaration>>,
    settings: OnceCell<settings::Settings>,
    welcome: OnceCell<Rc<settings::Welcome>>,
    first_open: RefCell<Option<FirstOpen>>,
    shown_notice: Cell<Option<(u64, NoticePrompt)>>,
    shown_search_hint: Cell<Option<u64>>,
    /// The backup copy this Ibis last said was waiting.
    told_newer_settings: Cell<Option<ibis_core::contract::Fingerprint>>,
    file: RefCell<Option<String>>,
    editor: RefCell<Option<String>>,
    writer_token: RefCell<Option<String>>,
    editor_delivering: Cell<bool>,
    library_extensions: RefCell<Vec<String>>,
    manuscript_extensions: RefCell<Vec<String>>,
    /// Choose Library waits for a discovery read before offering its sheet.
    offering_sources: Cell<bool>,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    rows: RefCell<Vec<Row>>,
    /// The commands on the latest screen, for the row menu.
    row_actions: RefCell<Vec<PickerAction>>,
    /// The engine targets a visible result or the chosen shelf entry.
    row_menu_target: RefCell<Option<ItemRef>>,
    /// Each row's own commands: copy its key, DOI or entry, open its PDF.
    row_menus: RefCell<Vec<PickerRowMenu>>,
    /// A row's menu is open; it sits under Search, so Search's keys leave it alone.
    row_menu_open: Cell<bool>,
    preview_pending: Cell<bool>,
    /// The row and input that asked for a menu while its citation was being formatted.
    menu_after_preview: Cell<Option<(ItemRef, u64)>>,
    /// The references Share These References hands to the Ibis window.
    share: RefCell<Vec<ItemRef>>,
    pending: RefCell<VecDeque<Input>>,
    search_revision: Cell<u64>,
    /// A refused search leaves the engine and the search field on different input.
    search_started: Cell<Option<Instant>>,
    loading: Cell<Option<u64>>,
    ticket: RefCell<Option<Preview>>,
    palette: RefCell<Option<PickerPalette>>,
    submit_keys: RefCell<Vec<Binding>>,
    online_result: RefCell<Option<String>>,
    reviewing_addition: Cell<bool>,
    accept_row_input: Cell<bool>,
    presses: Presses,
    clipboard_changes: Rc<Cell<u64>>,
    input_revision: Cell<u64>,
    closed: Cell<bool>,
    /// A lost connection was started again and has not opened yet.
    restarted: Cell<bool>,
    /// Alt held alone for a moment: the visible rows show the Alt+number that delivers them.
    numbers: RefCell<Option<glib::SourceId>>,
    numbering: Cell<bool>,
    picker_size: Cell<PickerSize>,
    placement: placement::Placement,
    double_click_sends: Cell<bool>,
    /// The next opening is the first on a new engine connection.
    new_connection: Cell<bool>,
    presentation: Cell<u64>,
    /// Settings > Citing > Show item type: a reference row leads with what it is, as on the Mac and Windows.
    show_item_type: Cell<bool>,
    can_suggest_manuscript: Cell<bool>,
    /// The value the shown rows were built with, so a change rebuilds them.
    shown_item_type: Cell<bool>,
    shown_practice: Cell<bool>,
}

/// Repeated works have distinct occurrences. If the selection was removed, focus
/// the row that took its place or the preceding row at the end of the list.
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
    pub(crate) fn start(self: &Rc<Self>, summoned: bool) {
        match Process::start_picker() {
            Ok((process, mut stream)) => {
                let id = process.id();
                self.loading.set(None);
                self.process.replace(Some(process));
                if let Some(mut changes) = stream.changes.take() {
                    let picker = Rc::downgrade(self);
                    glib::spawn_future_local(async move {
                        while let Some(notices) = changes.recv().await {
                            let Some(picker) = picker.upgrade() else { return };
                            if picker.closed.get() || picker.process.borrow().as_ref().map(Process::id) != Some(id) {
                                return;
                            }
                            for notice in notices {
                                match notice {
                                    engine::Notice::Job(_) => {} // Home has its own session.
                                    engine::Notice::Opened(opened) => picker.enqueue(Input::LibraryChanged(opened)),
                                    engine::Notice::Settings => picker.enqueue(Input::Ask(Turn::ReadSettings)),
                                    engine::Notice::Worker(change) => picker.enqueue(Input::Worker(change)),
                                    engine::Notice::Resync => picker.enqueue(Input::Ask(Turn::ResyncChanges)),
                                }
                            }
                        }
                        let Some(picker) = picker.upgrade() else { return };
                        let current = picker.process.borrow().as_ref().map(Process::id) == Some(id);
                        if current && !picker.closed.get() && picker.stream_is_idle() {
                            picker.connection_lost(true);
                        }
                    });
                }
                self.new_connection.set(true);
                self.request(
                    Turn::Open {
                        foreground_document: self.delivery.focus.take_document(),
                        editor: self.editor.borrow().clone(),
                        writer_token: self.writer_token.borrow().clone(),
                        file: self.file.borrow().clone(),
                        reload: false,
                        summoned,
                        paste_ready: self.paste_ready(),
                        app: self.delivery.focus.app(),
                    },
                    stream,
                );
            }
            Err(_) => self.disconnected(),
        }
    }

    // GTK exposes the local provider, even on desktops without a clipboard sequence.
    fn publish_copy(&self, content: &gdk::ContentProvider) -> bool {
        let clipboard = self.search.clipboard();
        clipboard.set_content(Some(content)).is_ok() && clipboard.content().as_ref() == Some(content)
    }

    fn begin_press(&self) -> Press {
        self.presses
            .begin(self.clipboard_changes.get(), self.search_revision.get())
    }

    /// A hidden window resumes on the warm engine, or restarts if disconnected.
    fn summoned(self: &Rc<Self>) {
        // A copy granted before the window was hidden or minimized never lands now.
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.advance_input();
        if self.process.borrow().is_none() {
            self.start(true);
            return;
        }
        let mut pending = self.pending.borrow_mut();
        let editor = self.editor.borrow().clone();
        if !pending
            .iter()
            .any(|input| matches!(input, Input::Open(id) if id == &editor))
        {
            pending.push_back(Input::Open(editor));
        }
        drop(pending);
        self.next();
    }

    fn stream_is_idle(&self) -> bool {
        let stream = self.stream.take();
        let idle = stream.is_some();
        self.stream.set(stream);
        idle
    }

    /// The connection ended: start once more when a summon found it gone,
    /// never replaying a copy or a settings change.
    fn connection_lost(self: &Rc<Self>, summoned: bool) {
        let summoned = summoned
            || self
                .pending
                .borrow()
                .iter()
                .any(|input| matches!(input, Input::Open(_)));
        self.disconnected();
        if summoned && !self.restarted.replace(true) {
            self.start(true);
        }
    }

    /// The text field the person types in.
    pub(crate) fn field(&self) -> Option<gtk::Text> {
        self.search.root()?.focus().and_downcast()
    }

    fn end_welcome_practice(self: &Rc<Self>) {
        if !self.welcome_practice.replace(false) {
            return;
        }
        self.presses.cancel();
        self.hide();
        if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
            window.set_visible(false);
            window.set_modal(false);
            window.set_transient_for(None::<&gtk::Window>);
            if let Some(view) = self.welcome.get() {
                view.window().set_transient_for(Some(&window));
                view.cancel_practice();
                if view.is_visible() {
                    view.window().present();
                }
            }
        }
        self.leave_practice();
    }

    fn leave_practice(self: &Rc<Self>) {
        if self.practice.replace(false) {
            self.practice_status.set_visible(false);
            self.practice_button.set_visible(false);
            self.sample_button.set_visible(false);
            // Never replay queued sample keystrokes against the restored library.
            self.pending.borrow_mut().retain(|input| {
                !matches!(
                    input,
                    Input::Edit(_) | Input::Press(..) | Input::Command(_) | Input::WelcomePractice
                )
            });
            self.applying_query.set(true);
            self.search.set_text("");
            self.applying_query.set(false);
            self.pending
                .borrow_mut()
                .push_front(Input::Open(self.editor.borrow().clone()));
        }
    }

    pub(crate) fn close(&self) {
        self.placement.cancel();
        self.presses.cancel();
        self.closed.set(true);
        self.cancel_notice_timer();
        self.cancel_speech();
        self.close_details();
        self.delivery.stop();
        self.first_open.take();
        drop(self.stream.take());
        drop(self.process.take());
    }

    /// Hides the picker without closing it: the draft waits to resume, as after a copy.
    fn step_aside(self: &Rc<Self>, window: &impl IsA<gtk::Widget>) {
        if self.welcome_practice.get() {
            return self.end_welcome_practice();
        }
        self.presses.cancel();
        self.editor.replace(None);
        self.hide();
        window.set_visible(false);
        if !self.practice.get() {
            self.enqueue(Input::Edit(PickerIntent::Dismiss));
        }
    }

    fn hide(&self) {
        if let Some(dialog) = self
            .search
            .root()
            .and_downcast::<adw::ApplicationWindow>()
            .and_then(|window| window.visible_dialog())
        {
            dialog.force_close();
        }
        self.placement.cancel();
        self.offering_sources.set(false);
        self.cancel_notice_timer();
        self.cancel_speech();
        self.notice_hovered.set(false);
        self.notice_focused.set(false);
        if let Some(id) = self.notice_paused.take() {
            self.pending
                .borrow_mut()
                .push_back(Input::Edit(PickerIntent::NoticeInteraction { id, paused: false }));
        }
        self.format.dismiss();
        self.close_details();
        self.close_peek();
        self.receipt.line.set_reveal_child(false);
        self.numbering.set(false);
        if let Some(timer) = self.numbers.take() {
            timer.remove();
        }
        show_row_numbers(&self.results, &[]);
        self.presentation.set(self.presentation.get().wrapping_add(1));
        self.advance_input();
    }

    fn focused_citation(&self) -> Option<PickerEditTarget> {
        if !self.references_shown.get() {
            return None;
        }
        self.entries
            .borrow()
            .get(self.details_selection.get())
            .map(|entry| entry.edit_target.clone())
    }

    fn disconnected(self: &Rc<Self>) {
        self.end_welcome_practice();
        self.offering_sources.set(false);
        self.cancel_delivery();
        self.cancel_notice_timer();
        self.cancel_speech();
        self.notice_paused.take();
        self.show_notice_controls(None);
        if let Some(first_open) = self.first_open.take() {
            first_open(false);
        }
        drop(self.stream.take());
        drop(self.process.take());
        self.pending.borrow_mut().clear();
        self.close_peek();
        self.peek_target.take();
        self.row_menu_target.take();
        self.shelf.take();
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.preview.set_text("");
        self.empty_card.set_visible(false);
        self.empty_title.set_visible(false);
        self.empty_detail.set_visible(false);
        for button in &self.empty_others {
            button.set_visible(false);
        }
        self.show_scopes(&[]);
        self.show_filters("", &[]);
        self.hint.set_text("");
        self.hint.set_visible(false);
        self.submit_keys.borrow_mut().clear();
        self.action_keys.borrow_mut().clear();
        self.show_citation_menu(&[]);
        self.shown_notice.take();
        self.shown_search_hint.take();
        self.copy.set_sensitive(false);
        if let Some(view) = self.settings.get() {
            view.unavailable();
        }
        if let Some(view) = self.welcome.get() {
            view.unavailable();
        }
        self.choose_library.set_sensitive(false);
        self.search.set_sensitive(false);
        self.check_document.set_visible(false);
        self.format.button.set_sensitive(false);
        self.set_status(&word("picker-native-engine-disconnected"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::citation::{DisplayNode, DisplayRun};

    #[test]
    fn a_summon_stops_an_answered_press_before_the_send() {
        let presses = Presses::default();
        let press = presses.begin(12, 4);
        let granted = presses.answer(press.id).unwrap();
        presses.cancel();
        assert!(!presses.current(granted, None));
        assert!(!presses.current(granted, Some(12)));
    }

    #[test]
    fn escape_then_copy_cannot_revive_a_delayed_return_on_the_same_search() {
        let presses = Presses::default();
        let first = presses.begin(12, 4);
        presses.cancel();
        let copy = presses.begin(12, 4);
        assert!(presses.answer(first.id).is_none());
        assert!(!presses.current(first, Some(12)));
        assert_eq!(presses.answer(copy.id).unwrap().id, copy.id);
        assert!(presses.answer(copy.id).is_none());
    }

    #[test]
    fn a_row_copy_keeps_its_own_clipboard_count_and_permission() {
        let presses = Presses::default();
        assert!(!Presses::copies(PickerRowAction::QuickLookPdf));
        for action in [
            PickerRowAction::CopyCitation,
            PickerRowAction::CopyEntry,
            PickerRowAction::CopySelection,
        ] {
            assert!(Presses::copies(action));
            let row = presses.begin(12, 4);
            assert!(presses.current(row, Some(12)));
            assert!(!presses.current(row, Some(13)));
            presses.cancel();
            assert!(!presses.current(row, Some(12)));
        }
    }

    #[test]
    fn typing_and_companion_focus_keep_the_granted_search() {
        let presses = Presses::default();
        let search = Cell::new(4);
        let press = presses.begin(12, search.get());
        search.set(5);
        presses.deactivated(true, true);
        let granted = presses.answer(press.id).unwrap();
        assert_ne!(granted.search, search.get());
        assert!(presses.current(granted, Some(12)));
        presses.deactivated(false, false);
        assert!(presses.current(granted, None));
        presses.deactivated(false, true);
        assert!(!presses.current(granted, None));
    }

    #[test]
    fn the_launcher_keeps_close_on_the_side_the_desktop_chose() {
        assert_eq!(only_close("close,minimize,maximize:appmenu"), "close:");
        assert_eq!(only_close("appmenu:minimize,maximize,close"), ":close");
        assert_eq!(only_close(""), ":close");
    }

    #[test]
    fn a_lookup_keeps_the_text_its_own_screen_showed() {
        let screen = |sends: &str| PickerAction {
            id: PickerActionId::LookupOnline,
            symbol: String::new(),
            checked: None,
            may_repeat: false,
            citation_menu: false,
            intent: Some(Box::new(PickerIntent::Online {
                command: PickerActionId::LookupOnline,
                sends: Some(sends.to_owned()),
            })),
            deliver: None,
            edit_target: None,
            short_label: String::new(),
            description: String::new(),
            accessible_name: String::new(),
            label: String::new(),
            group: None,
            enabled: true,
            refusal: None,
            keys: Vec::new(),
        };
        let sends = |intent| match intent {
            Some(PickerIntent::Online { sends, .. }) => sends,
            _ => panic!("no lookup"),
        };
        assert_eq!(
            sends(commands::pressed_lookup(&screen("tidal maps"))).as_deref(),
            Some("tidal maps")
        );
        // Pressed before this screen came, so nobody saw its text yet.
        assert_eq!(sends(commands::late_intent(&screen("a pasted paragraph"))), None);
        let off = PickerAction {
            enabled: false,
            ..screen("tidal maps")
        };
        assert!(commands::pressed_lookup(&off).is_none() && commands::late_intent(&off).is_none());
    }

    #[test]
    fn preview_keeps_the_explicit_library_with_the_page() {
        let args = ["--file", "/tmp/invented.bib", "--page", "xiv"].map(std::ffi::OsString::from);
        let options = preview_options(&args).unwrap();
        assert_eq!(options.library.as_deref(), Some("/tmp/invented.bib"));
        assert_eq!(options.page.as_deref(), Some("xiv"));
        assert!(preview_options(&args[..3]).is_none());
    }

    #[test]
    fn rich_preview_marks_styled_runs_and_escapes_text() {
        let run = |text: &str, italic| DisplayRun {
            text: text.to_owned(),
            italic,
            ..DisplayRun::default()
        };
        let display = DisplayTree {
            nodes: vec![DisplayNode {
                item: Some(0),
                content: vec![
                    run("Reed & Vale, ", false),
                    run("Maps <new>", true),
                    run(", 2025", false),
                ],
                blocks: Vec::new(),
            }],
        };
        assert_eq!(
            display_markup(&display, "Reed & Vale, Maps <new>, 2025").as_deref(),
            Some("Reed &amp; Vale, <i>Maps &lt;new&gt;</i>, 2025")
        );
        assert_eq!(display_markup(&display, "different text"), None);
        let plain = DisplayTree {
            nodes: vec![DisplayNode {
                item: None,
                content: vec![run("(Reed, 2025)", false)],
                blocks: Vec::new(),
            }],
        };
        assert_eq!(display_markup(&plain, "(Reed, 2025)"), None);
    }

    fn invented_row(date: &str) -> Row {
        serde_json::from_value(serde_json::json!({
            "id": { "library": "invented", "key": "lanterns" },
            "cite": "0".repeat(64),
            "title": "Lantern gardens",
            "authors": ["Imani Vale"],
            "first_author": "Vale",
            "author_count": 1,
            "year": null,
            "date_text": date,
            "journal": null,
            "item_type": null,
            "kind": "article",
            "kind_label": "Article",
            "citation_key": "lanterns",
            "full_byline": format!("Imani Vale · {date}"),
            "bylines": ["Imani Vale"],
            "line_parts": [],
            "match_reasons": [],
        }))
        .unwrap()
    }

    fn citation_entry(id: u64, index: usize, revision: u64) -> PickerEntry {
        PickerEntry {
            row: invented_row("2024"),
            details: Default::default(),
            added: true,
            edit_target: PickerEditTarget {
                item: invented_row("2024").id,
                index,
                revision,
                occurrence: Some(id),
            },
            note: None,
            locator_kind: ibis_core::contract::LocatorTerm::Page,
        }
    }

    #[test]
    fn details_follow_a_repeated_occurrence_through_reorder_and_removal() {
        let before = [
            citation_entry(7, 0, 1),
            citation_entry(9, 1, 1),
            citation_entry(12, 2, 1),
        ];
        let after = [
            citation_entry(9, 0, 2),
            citation_entry(7, 1, 2),
            citation_entry(12, 2, 2),
        ];
        let opened = &before[1].edit_target;
        assert_eq!(
            citation::current_occurrence(&after, opened).as_ref(),
            Some(&after[0].edit_target)
        );
        assert!(citation::current_occurrence(&after[1..], opened).is_none());
        assert_eq!(restored_selection(&before, &after, 1), 0);
        assert_eq!(restored_selection(&before, &after, 0), 1);
        assert_eq!(restored_selection(&after, &after[1..], 0), 0);
        assert_eq!(restored_selection(&after, &after[..2], 2), 1);
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn late_results_leave_focus_in_the_draft_and_return_sends_the_current_occurrence() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.CitationDraft")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.locators.replace(vec![PickerLocator {
            term: ibis_core::contract::LocatorTerm::Page,
            name: "Page".into(),
            short_name: "p.".into(),
        }]);
        picker.details_button.set_visible(true);
        window.present();
        let opened = citation_entry(9, 1, 1);
        picker.update_citation(vec![citation_entry(7, 0, 1), opened.clone()]);
        picker.show_references(1);
        let until = Instant::now() + Duration::from_secs(2);
        while picker.details_header.width() == 0 && Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
        picker.open_editor(&opened.edit_target, true, None);
        let page = picker.field().unwrap();
        page.set_text("73");
        let moved = citation_entry(9, 0, 2);
        picker.update_citation(vec![moved.clone(), citation_entry(7, 1, 2)]);
        assert_eq!(picker.field().as_ref(), Some(&page));
        assert_eq!(picker.details_selection.get(), 0);
        let row = page.ancestor(adw::EntryRow::static_type()).unwrap();
        row.emit_by_name::<()>("entry-activated", &[]);
        let pending = picker.pending.borrow();
        assert!(matches!(
            pending.back(),
            Some(Input::Press(_, PickerIntent::Enter { .. }))
        ));
        assert!(matches!(pending.iter().rev().nth(1),
            Some(Input::Edit(PickerIntent::Details { target, details, .. }))
            if target == &moved.edit_target && details.locator.as_ref().unwrap().value == "73"));
        drop(pending);
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn popover_rejects_held_return_and_opens_the_staged_paper() {
        use gdk::ModifierType as Mod;
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.CitationKeys")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        let item = invented_row("2024").id;
        picker.action_keys.replace(vec![
            (
                PickerActionId::OpenReference,
                vec![Binding::parse("Control+Return").unwrap()],
            ),
            (PickerActionId::Page, vec![Binding::parse("Alt+Return").unwrap()]),
        ]);
        picker.add_key.replace(Binding::parse("Shift+Return"));
        let press = |modifiers| {
            picker.citation_popover_key(gdk::Key::Return, 36, modifiers, &item, || {
                panic!("A held key applied the draft")
            })
        };
        picker.pending.borrow_mut().clear();
        assert_eq!(press(Mod::empty()), glib::Propagation::Proceed);
        for modifiers in [Mod::empty(), Mod::ALT_MASK, Mod::SHIFT_MASK] {
            assert_eq!(press(modifiers), glib::Propagation::Stop);
        }
        picker.held_key.set(None);
        assert_eq!(press(Mod::CONTROL_MASK), glib::Propagation::Stop);
        assert!(matches!(picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::OpenReference { item: Some(id) })) if id == &item));
        assert_eq!(press(Mod::CONTROL_MASK), glib::Propagation::Stop);
        assert_eq!(picker.pending.borrow().len(), 1);
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn large_results_fit_four_whole_rows() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerRows")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        let settings = window.settings();
        let dpi = settings.gtk_xft_dpi();
        settings.set_gtk_xft_dpi(2 * 96 * 1024);
        picker.fit_frame();
        for _ in 0..10 {
            let (row, _) = reference_row(&invented_row("2026"), None, None, false);
            row.set_height_request(109);
            picker.results.append(&row);
        }
        window.present();
        let until = Instant::now() + Duration::from_secs(2);
        let view = picker.results.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        // Large type gets room for at least four whole rows. The viewport
        // must still end on a row boundary if it has room for more.
        let fits = || {
            let bottom = |i| {
                let row = picker.results.row_at_index(i).unwrap();
                row.compute_bounds(&view)
                    .filter(|r| r.height() > 0.)
                    .map(|r| r.y() + r.height())
            };
            bottom(3).is_some_and(|edge| edge <= view.height() as f32)
                && (3..10).any(|i| bottom(i) == Some(view.height() as f32))
        };
        while !fits() && Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
        let whole = fits();
        settings.set_gtk_xft_dpi(dpi);
        assert!(whole, "viewport {}", view.height());
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn the_list_scrolls_inside_the_same_frame_as_results_change() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerSize")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.fit_frame();
        window.present();
        let layout = || {
            picker.fit_frame();
            let wait = glib::MainLoop::new(None, false);
            let done = wait.clone();
            glib::timeout_add_local_once(Duration::from_millis(150), move || done.quit());
            wait.run();
            let footer = picker.footer.compute_bounds(&window).unwrap();
            (window.width(), window.height(), footer.y(), footer.height())
        };
        let empty = layout();
        picker.search.set_text("lanterns");
        picker.preview.set_text("(Vale 2026)");
        picker.details_button.set_visible(true);
        picker.copy.set_visible(true);
        let append = || {
            let (row, _) = reference_row(&invented_row("2026"), None, None, false);
            row.set_height_request(109);
            picker.results.append(&row);
        };
        append();
        assert_eq!(layout(), empty);
        picker.search.set_text("lantern");
        for _ in 1..12 {
            append();
        }
        assert_eq!(layout(), empty);
        let last = picker.results.row_at_index(11).unwrap();
        picker.results.select_row(Some(&last));
        picker.reveal_row(&last);
        assert_eq!(layout(), empty);
        let view = picker.results.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
        let bounds = last.compute_bounds(&view).unwrap();
        assert!(bounds.y() >= 0. && bounds.y() + bounds.height() <= view.height() as f32);
        assert!(picker.results.adjustment().unwrap().value() > 0.);
        window.set_default_size(empty.0, empty.1 - layout_tokens::PICKER_ROW_MEDIUM as i32);
        let smaller = layout();
        assert!(smaller.1 < empty.1 && picker.copy.is_mapped());
        picker.results.remove_all();
        picker.search.set_text("");
        picker.copy.set_visible(false);
        picker.details_button.set_visible(false);
        assert_eq!(layout(), smaller);
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn the_reading_view_shows_inert_text_turns_in_place_and_stays_closed() {
        use ibis_core::contract::picker::{PickerReading, PickerReadingTurn};
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerReading")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        window.present();
        let show = |text: &str, turned| {
            let value = PickerReading {
                title: "Reading View".into(),
                reference: "Alder".into(),
                item: ItemRef {
                    library: ibis_core::contract::LibraryId::digest(b"invented reading"),
                    key: "alder".into(),
                },
                attachment: "invented".into(),
                file: Some("1. page.html".into()),
                note: "Text only.".into(),
                text: text.into(),
                position: Some("Part 1 of 2".into()),
                previous: None,
                next: Some(PickerReadingTurn {
                    label: "Next Part".into(),
                    part: 2,
                }),
                open: Some("Open Original".into()),
                turned,
            };
            picker.perform_effect(PickerEffect::Reading { value }, None);
        };
        let shown = |dialog: &adw::Dialog| {
            let view = dialog.child().unwrap().downcast::<adw::ToolbarView>().unwrap();
            let scroll = view.content().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let text = scroll.child().unwrap().downcast::<gtk::TextView>().unwrap();
            assert!(!text.is_editable());
            text.buffer()
                .text(&text.buffer().start_iter(), &text.buffer().end_iter(), false)
        };
        show("<b>Gulls</b>", false);
        let dialog = window.visible_dialog().unwrap();
        assert_eq!(shown(&dialog), "Alder\n1. page.html\nText only.\n\n<b>Gulls</b>");
        show("Terns", true);
        assert_eq!(window.visible_dialog().as_ref(), Some(&dialog));
        assert!(shown(&dialog).ends_with("Terns"));
        dialog.force_close();
        assert!(
            picker
                .pending
                .borrow()
                .iter()
                .any(|input| matches!(input, Input::Edit(PickerIntent::CloseReading {})))
        );
        show("Late part", true);
        assert!(window.visible_dialog().is_none());
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn picker_highlights_show_only_the_current_reply_as_read_only_text() {
        use ibis_core::contract::picker::{PickerHighlight, PickerHighlights};
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerHighlights")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        window.present();
        let show = |value| {
            picker.perform_effect(PickerEffect::Highlights { value }, None);
            let dialog = window.visible_dialog().unwrap();
            assert_eq!(dialog.title(), "Highlights");
            let view = dialog.child().unwrap().downcast::<adw::ToolbarView>().unwrap();
            let scroll = view.content().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let text = scroll.child().unwrap().downcast::<gtk::TextView>().unwrap();
            assert!(!text.is_editable());
            text.buffer()
                .text(&text.buffer().start_iter(), &text.buffer().end_iter(), false)
        };
        let first = show(PickerHighlights {
            title: "Highlights".into(),
            reference: "Alder".into(),
            message: None,
            marks: vec![PickerHighlight {
                page: Some("p. 4".into()),
                quote: "<b>Gulls</b>".into(),
                comment: Some("My note".into()),
            }],
        });
        assert_eq!(first, "Alder\n\np. 4\n<b>Gulls</b>\nMy note");
        picker.hide();
        assert!(window.visible_dialog().is_none());
        let second = show(PickerHighlights {
            title: "Highlights".into(),
            reference: "Birch".into(),
            message: Some("No highlights".into()),
            marks: vec![],
        });
        assert_eq!(second, "Birch\n\nNo highlights");
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn a_message_comes_and_goes_without_moving_the_search_or_the_citation() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerFrame")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.update_empty_actions();
        assert!(!picker.empty_actions.get_visible());
        picker.sample_button.set_visible(true);
        picker.update_empty_actions();
        assert!(picker.empty_actions.get_visible());
        picker.preview.set_text("(Vale 2025)");
        picker.details_button.set_visible(true);
        window.present();
        let places = || {
            let until = Instant::now() + Duration::from_millis(500);
            while Instant::now() < until {
                glib::MainContext::default().iteration(false);
            }
            [
                picker.search.upcast_ref::<gtk::Widget>(),
                picker.shelf_home.upcast_ref(),
            ]
            .map(|part| {
                let bounds = part.compute_bounds(&window).expect("a part of the window");
                (bounds.y(), bounds.height())
            })
        };
        let quiet = places();
        assert!(quiet[1].0 > quiet[0].0, "the citation is under the search");
        picker.set_status("One invented message");
        assert_eq!(places(), quiet);
        picker.set_status("");
        assert_eq!(places(), quiet);
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn check_document_names_only_the_file_and_stays_out_of_practice() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerDocument")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.document_extensions.replace(vec!["md".into()]);
        picker.set_document(Some("/invented/Salt Marsh.md".into()));
        assert!(picker.check_document.get_visible());
        let label = picker.check_document.label().unwrap();
        assert!(label.contains("Salt Marsh.md") && !label.contains("invented"));
        picker.practice.set(true);
        picker.update_search_tools();
        assert!(!picker.check_document.get_visible());
        picker.practice.set(false);
        picker.set_document(None);
        assert_eq!(
            picker.check_document.label().as_deref(),
            Some(word("home-check-document").as_str())
        );
        assert!(picker.document_path.borrow().is_none());
        window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn picker_routes_commands_and_resets_its_surface_without_losing_search() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.PickerCommands")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let PickerWindow { window, picker } = Picker::new_window(&app, None);
        picker.revision.set(17);
        let scopes: Vec<PickerScopeSuggestion> =
            serde_json::from_str(r#"[{"label":"東京","query":"in:東京 "}]"#).unwrap();
        picker.show_scopes(&scopes);
        let choice = picker.scopes.first_child().and_downcast::<gtk::Button>().unwrap();
        assert_eq!(choice.label().as_deref(), Some("東京"));
        picker.composing.set(true);
        assert!(!picker.scope_key(gdk::Key::Tab));
        picker.composing.set(false);
        assert!(!picker.scope_key(gdk::Key::Return) && !picker.scope_key(gdk::Key::Down));
        assert!(picker.scope_key(gdk::Key::Tab));
        choice.emit_clicked();
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::CompleteScope { shown: 17, index: 0 }))
        ));
        let filters: Vec<PickerFilter> =
            serde_json::from_str(r#"[{"start":5,"label":"Chapter 2","remove":"Remove Chapter 2"}]"#).unwrap();
        picker.show_filters("tide in:东京 ", &filters);
        let chip = picker.filters.first_child().and_downcast::<gtk::Button>().unwrap();
        assert_eq!(chip.tooltip_text().as_deref(), Some("Remove Chapter 2"));
        chip.emit_clicked();
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::RemoveFilter { start: 5, .. }))
        ));
        // A failed Copy must not retype the query and revive a removed paper.
        // A corrected Copy already restored the chosen paper. Never add the first match to it.
        picker.search.set_text("island");
        let submitted = picker.search_revision.get();
        picker.pending.borrow_mut().clear();
        for restored in [false, true] {
            picker.search_after_delivery(submitted, false, restored);
            assert!(matches!(
                picker.pending.borrow_mut().pop_front(),
                Some(Input::Ask(Turn::Recover(_)))
            ));
            assert!(picker.pending.borrow().is_empty());
            assert_eq!(picker.search_revision.get(), submitted);
        }

        picker.search.set_text("lantern gardens");
        picker.search_after_delivery(submitted, false, true);
        assert_eq!(picker.pending.borrow().len(), 1);
        assert!(
            matches!(picker.pending.borrow().back(), Some(Input::Edit(PickerIntent::Type { query })) if query == "lantern gardens")
        );
        assert!(!picker.scope_key(gdk::Key::Tab));
        assert!(!picker.search.text().is_empty());

        // A delayed confirmation reopens before the new search. Its reply
        // cannot replace what was typed, or echo a synthetic edit back.
        picker.perform_effect(PickerEffect::ReopenLibrary {}, None);
        picker.apply_reply_query("older query", false);
        assert_eq!(picker.search.text(), "lantern gardens");
        assert!(matches!(
            picker.pending.borrow_mut().pop_front(),
            Some(Input::ReopenLibrary)
        ));
        assert!(
            matches!(picker.pending.borrow_mut().pop_front(), Some(Input::Edit(PickerIntent::Type { query })) if query == "lantern gardens")
        );
        // If the same library reopens, its previous search can resume.
        picker.perform_effect(PickerEffect::ReopenLibrary {}, None);
        assert!(matches!(
            picker.pending.borrow_mut().pop_front(),
            Some(Input::ReopenLibrary)
        ));
        picker.apply_reply_query("older query", false);
        assert_eq!(picker.search.text(), "older query");
        assert!(picker.pending.borrow().is_empty());

        picker.run_command(PickerActionId::ClearSearch);
        assert!(picker.search.text().is_empty());
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::ClearSearch))
        ));

        // No stream is attached here. The engine owns Keep Open and the pin
        // follows its reply, so test the requests that actually leave GTK.
        picker.run_command(PickerActionId::KeepOpen);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Command(PickerActionId::KeepOpen))
        ));
        picker.run_command(PickerActionId::Actions);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Edit(PickerIntent::OpenPalette { target: None }))
        ));
        picker.run_command(PickerActionId::Library);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Ask(Turn::Discover))
        ));
        picker.run_command(PickerActionId::QuickLookPdf);
        assert!(matches!(
            picker.pending.borrow().back(),
            Some(Input::Command(PickerActionId::QuickLookPdf))
        ));
        picker.section_heads.replace(vec![SectionHead {
            index: 0,
            kind: PickerSectionKind::Closest,
            title: Some("Only lantern".into()),
            word: Some(("lantern zzqxv".into(), "lantern".into())),
            more: None,
        }]);
        let row = gtk::ListBoxRow::new();
        picker.results.append(&row);
        picker.search.set_text("lantern gardens");
        window.present();
        row.header().and_downcast::<gtk::Button>().unwrap().emit_clicked();
        assert_eq!(picker.search.text(), "lantern gardens");
        let surface = window.surface().unwrap();
        picker.run_command(PickerActionId::ResetPosition);
        assert_ne!(window.surface().unwrap(), surface);
        assert_eq!(picker.search.text(), "lantern gardens");
        window.close();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn details_translates_the_engine_named_form_choices_into_intents() {
        use ibis_core::contract::CitationForm;

        let forms = [
            PickerForm {
                form: CitationForm::Normal,
                name: word("form-normal"),
            },
            PickerForm {
                form: CitationForm::AuthorOnly,
                name: word("form-author-only"),
            },
            PickerForm {
                form: CitationForm::YearOnly,
                name: word("form-year-only"),
            },
        ];
        let entry = PickerEntry {
            row: invented_row("2024"),
            details: Default::default(),
            added: true,
            edit_target: PickerEditTarget {
                item: invented_row("2024").id,
                index: 0,
                revision: 1,
                occurrence: Some(42),
            },
            note: None,
            locator_kind: ibis_core::contract::LocatorTerm::Page,
        };
        let item = entry.row.id.clone();
        let intents = Rc::new(RefCell::new(Vec::new()));
        let sent = intents.clone();
        let (editor, _) = details::editor(
            &entry,
            &[],
            &forms.iter().collect::<Vec<_>>(),
            &[],
            || {},
            move |intent| sent.borrow_mut().push(intent),
            || {},
        );
        let choices = editor
            .last_child()
            .and_then(|rows| rows.last_child())
            .and_downcast::<adw::ComboRow>()
            .unwrap();
        assert_eq!(choices.title(), word("citation-details-form"));
        let model = choices.model().unwrap();
        for (index, form) in forms.iter().enumerate() {
            let option = model.item(index as u32).and_downcast::<gtk::StringObject>().unwrap();
            assert_eq!(option.string(), form.name);
        }
        choices.set_selected(1);
        choices.set_selected(2);
        assert_eq!(intents.borrow().len(), 2);
        for (intent, expected) in intents
            .take()
            .into_iter()
            .zip([CitationForm::AuthorOnly, CitationForm::YearOnly])
        {
            let PickerIntent::Details { target, details, .. } = intent else {
                panic!("expected citation details")
            };
            assert_eq!(target, entry.edit_target);
            assert_eq!(target.item, item);
            assert_eq!(details.form, Some(expected));
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn row_keeps_the_literal_date_in_its_byline_and_tooltip() {
        let date = "The first week of spring in the year the imaginary city opened its lantern gardens";
        let mut reference = invented_row(date);
        reference.title = "A very long title about the lantern gardens ".repeat(5);
        let (row, trailing) = reference_row(&reference, None, None, false);
        assert!(trailing.first_child().is_none());
        let content = row.child().unwrap().first_child().unwrap();
        let byline = content
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .next_sibling()
            .and_downcast::<gtk::Label>()
            .unwrap();
        let title = byline.prev_sibling().and_downcast::<gtk::Label>().unwrap();
        assert_eq!(title.lines(), 2);
        assert_eq!(title.ellipsize(), gtk::pango::EllipsizeMode::End);
        assert!(row.tooltip_text().unwrap().contains(&reference.title));
        let height = |width| byline.measure(gtk::Orientation::Vertical, width).1;
        assert_eq!(height(160), height(680));
        assert_eq!(byline.text(), format!("Imani Vale · {date}"));
        assert!(row.tooltip_text().is_some_and(|text| text.contains(date)));
        assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));

        let mut command = reference;
        command.full_byline = word("picker-native-select-reference");
        command.bylines = vec![command.full_byline.clone()];
        let disabled = command_row(&command, &[]);
        assert!(disabled.tooltip_text().is_none());
        command.title = "Reload Library".into();
        for (binding, label) in [
            ("Escape", "Escape"),
            ("Control+Shift+f", "Shift+Ctrl+F"),
            ("Control+Shift+o", "Shift+Ctrl+O"),
            ("Control+r", "Ctrl+R"),
            ("Control+,", "Ctrl+,"),
            ("Control++", "Ctrl++"),
        ] {
            command.bylines = vec![binding.into()];
            command.full_byline = binding.into();
            let row = command_row(&command, &[]);
            let shortcut = row.child().unwrap().last_child().and_downcast::<gtk::Label>().unwrap();
            assert_eq!(shortcut.text(), label);
            assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
        }
    }
}
