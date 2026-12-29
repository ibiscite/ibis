//! GNOME's native PDF Preview window.
use crate::{
    design,
    layout_tokens::{READER_PAGE_MARGIN, READER_PAGE_MAX},
    preview_client::Client,
    preview_page::{Page, SelectionInput},
    word, word_with,
};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::picker::PickerReaderPage;
use ibis_core::contract::preview::{
    PreviewAnchor, PreviewCommand as Command, PreviewCommandNeeds as Needs, PreviewEffect as Effect, PreviewHit as Hit,
    PreviewNext, PreviewPageReply as PageMeta, PreviewPlace, PreviewRecovery, PreviewRect, PreviewReply as Reply,
    PreviewSelection as Selection, PreviewShortcut as Shortcut,
};
use ibis_engine::preview::PageInfo;
use ibis_engine::preview::contract::{
    PreviewActRequest, PreviewAction as Action, PreviewCatalogueRequest, PreviewDocRequest, PreviewFindRequest,
    PreviewGoTo, PreviewGoToRequest, PreviewOpenRequest, PreviewPageChoices, PreviewPageField, PreviewPageRequest,
    PreviewPlaceRequest, PreviewPoint, PreviewReleaseRequest, PreviewSelectRequest, PreviewSelectionMode,
    PreviewTargetRequest,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod cite;
mod link;
mod parallel;
mod passage;
use passage::{Intent, Origin, Outcome, Passage};

fn page_marks(
    page: u32,
    hits: &[Hit],
    current: Option<usize>,
    selection: Option<&Selection>,
) -> (Vec<PreviewRect>, Vec<PreviewRect>) {
    let mut matches = Vec::new();
    let mut active = Vec::new();
    for (index, hit) in hits.iter().enumerate().filter(|(_, hit)| hit.place.page == page) {
        if current == Some(index) {
            active.extend_from_slice(&hit.rects);
        } else {
            matches.extend_from_slice(&hit.rects);
        }
    }
    if let Some(selection) = selection {
        for mark in selection.rects_by_page.iter().filter(|mark| mark.page == page) {
            active.extend_from_slice(&mark.rects);
        }
    }
    (matches, active)
}

const PAGE_GAP: f64 = 44.0;

fn page_width(viewport: i32, manual: Option<i32>) -> i32 {
    let (margin, most) = (READER_PAGE_MARGIN as i32, READER_PAGE_MAX as i32);
    manual.unwrap_or_else(|| (viewport - 2 * margin).clamp(300, most))
}

#[derive(Default)]
struct Flow {
    epoch: u64,
    width: i32,
    viewport: i32,
    heights: Vec<f64>,
    loaded: std::collections::BTreeMap<u32, Rc<PageSlot>>,
    pending: std::collections::BTreeSet<u32>,
    failed: std::collections::BTreeSet<u32>,
    wanted: (u32, u32),
}

impl Flow {
    fn height(&self, page: u32) -> f64 {
        self.heights
            .get(page.saturating_sub(1) as usize)
            .copied()
            .unwrap_or(800.0)
    }

    fn top(&self, page: u32) -> f64 {
        self.heights.iter().take(page.saturating_sub(1) as usize).sum()
    }

    fn page_at(&self, y: f64) -> u32 {
        let mut top = 0.0;
        for (index, height) in self.heights.iter().enumerate() {
            top += height;
            if top > y {
                return index as u32 + 1;
            }
        }
        self.heights.len().max(1) as u32
    }

    fn points_to_pixels(&self, page: u32) -> f64 {
        self.loaded.get(&page).map_or(0.001, |slot| slot.points_to_pixels)
    }
}

struct PageSlot {
    page: Rc<Page>,
    points_to_pixels: f64,
    width_millipoints: i32,
    meta: RefCell<PageMeta>,
    text_loaded: Cell<bool>,
}

struct Reader {
    client: Client,
    window: glib::WeakRef<adw::ApplicationWindow>,
    close_handler: Cell<Option<glib::SignalHandlerId>>,
    handle_key: RefCell<Option<ibis_core::contract::Fingerprint>>,
    reference: RefCell<Option<ibis_core::contract::ItemRef>>,
    title: gtk::Label,
    byline: gtk::Label,
    change_selection: gtk::Box,
    split: adw::OverlaySplitView,
    scroll: gtk::ScrolledWindow,
    strip: gtk::Fixed,
    flow: RefCell<Flow>,
    jump: Cell<Option<PreviewPlace>>,
    contents: gtk::Box,
    pages: gtk::StringList,
    page_list: gtk::ListView,
    page_selection: gtk::SingleSelection,
    thumbnails: tokio::sync::Semaphore,
    indicator: gtk::Label,
    announced_page: Cell<u32>,
    status: gtk::Label,
    retry_page: gtk::Button,
    page_error: Cell<Option<u32>>,
    cite: gtk::Button,
    can_cite: Cell<bool>,
    link: gtk::Button,
    linking: Cell<bool>,
    reading: tokio::sync::watch::Sender<u64>,
    review: glib::WeakRef<adw::Dialog>,
    print: gtk::Button,
    handoff: gtk::Button,
    zotero: gtk::Button,
    back: gtk::Button,
    forward: gtk::Button,
    stack: adw::ViewStack,
    match_page: adw::ViewStackPage,
    inferred: gtk::Label,
    position: gtk::Button,
    find_button: gtk::Button,
    find_bar: gtk::Box,
    find: gtk::SearchEntry,
    find_count: gtk::Label,
    /// Reads the scanned pages and searches their words too.
    find_scans: gtk::Button,
    searching: gtk::Spinner,
    highlights: gtk::Box,
    highlight_page: adw::ViewStackPage,
    matches: gtk::Box,
    current_hit: Cell<Option<usize>>,
    incomplete: RefCell<Option<String>>,
    anchor_hit: RefCell<Option<Hit>>,
    anchored_query: RefCell<Option<String>>,
    hits: RefCell<Vec<Hit>>,
    saved: RefCell<Vec<ibis_core::contract::preview::PreviewHighlight>>,
    find_revision: Cell<u64>,
    shortcuts: RefCell<Vec<Shortcut>>,
    commands: RefCell<Vec<Command>>,
    scroll_revision: Cell<u64>,
    scale_y: Cell<f64>,
    resize_revision: Cell<u64>,
    tile_generation: Cell<u64>,
    open: Cell<bool>,
    doc: Cell<Option<u64>>,
    page_count: Cell<u32>,
    place: Cell<PreviewPlace>,
    page_revision: Cell<u64>,
    manual_width: Cell<Option<i32>>,
    selection: RefCell<Passage>,
    history: RefCell<(Vec<PreviewPlace>, Vec<PreviewPlace>)>,
    picker_updated: Box<dyn Fn(PreviewNext)>,
    identity: RefCell<Option<ibis_core::contract::Fingerprint>>,
    follow_generation: Cell<u64>,
    pages_field: cite::Pages,
    page_dialog: glib::WeakRef<adw::AlertDialog>,
}

/// Under a page in the sidebar: its printed number, or else its place in the PDF.
fn short_label(meta: &PageMeta) -> String {
    let place = || word_with("preview-pdf-page", &[("page", &meta.page.to_string())]);
    meta.label.clone().unwrap_or_else(place)
}

fn page_widget(meta: &PageMeta, width: i32, scale: u32) -> Option<Page> {
    let info = PageInfo {
        page: meta.page,
        width: meta.width,
        height: meta.height,
        rotation: meta.rotation,
        label: meta.label.clone(),
    };

    let page = Page::new(info, &meta.indicator, width, scale)?;
    page.widget
        .update_property(&[gtk::accessible::Property::Description(&meta.description)]);
    Some(page)
}

pub(super) fn sentence(words: &[ibis_core::contract::preview::PreviewWords]) -> gtk::Label {
    let label = gtk::Label::builder().wrap(true).xalign(0.0).selectable(true).build();
    let mut text = String::new();
    for word in words {
        if word.found {
            text.push_str("<b>");
        }
        text.push_str(&glib::markup_escape_text(&word.text));
        if word.found {
            text.push_str("</b>");
        }
    }
    label.set_markup(&text);
    label
}

pub fn peek(
    (slot, passage): (&gtk::Box, gtk::Box),
    client: Client,
    target: PreviewTargetRequest,
    library: Option<String>,
    revision: u64,
    expand: Rc<dyn Fn(Location)>,
    updated: Rc<dyn Fn(PreviewNext)>,
) {
    let slot = slot.downgrade();
    glib::spawn_future_local(async move {
        glib::timeout_future(std::time::Duration::from_millis(300)).await;
        let current = || slot.upgrade().is_some_and(|view| view.root().is_some());
        let request = PreviewOpenRequest {
            target,
            library_file: library,
            peek: Some(revision),
            handoff: None,
            printed: None,
            words: None,
        };
        let result = client.request_preview_open(&request, current).await;
        let Some(view) = slot.upgrade().filter(|_| current()) else {
            return;
        };
        let opened = match result {
            Ok(Reply::Open { value }) => value,
            other => {
                let (message, recovery, retry) = match other {
                    Ok(Reply::Failure {
                        message,
                        recovery,
                        retry,
                        ..
                    }) => (message, recovery, retry),
                    _ => (word("picker-native-request-failed"), None, false),
                };
                view.append(&gtk::Label::builder().label(&message).wrap(true).xalign(0.0).build());
                if retry {
                    let button = gtk::Button::with_label(&word("preview-retry"));
                    let retry_slot = slot.clone();
                    button.connect_clicked(move |_| {
                        if let Some(view) = retry_slot.upgrade() {
                            while let Some(child) = view.first_child() {
                                view.remove(&child);
                            }
                            peek(
                                (&view, passage.clone()),
                                client.clone(),
                                request.target.clone(),
                                request.library_file.clone(),
                                revision,
                                expand.clone(),
                                updated.clone(),
                            );
                        }
                    });
                    view.append(&button);
                }
                if let Some(recovery) = recovery {
                    view.append(&peek_recovery(slot.clone(), recovery));
                }
                return;
            }
        };
        let page = opened.anchor.place.page;
        let anchor = opened.anchor;
        if let Some(words) = anchor.hit.as_ref().and_then(|hit| hit.sentence.as_deref())
            && passage.first_child().is_none()
        {
            passage.append(&sentence(words));
            passage.set_visible(true);
        }
        for said in [&anchor.quote, &opened.passage].into_iter().flatten() {
            let label = gtk::Label::builder().label(said).wrap(true).xalign(0.0).build();
            view.append(&label);
        }
        let marks = anchor.hit.as_ref().map(|hit| hit.rects.clone()).unwrap_or_default();
        let expand = Rc::new(move |asks_page| {
            expand(Location::from_peek(revision, anchor.clone(), asks_page));
        });
        if let Some(label) = opened.peek_open_label {
            let open = gtk::Button::with_label(&label);
            let show = expand.clone();
            open.connect_clicked(move |_| show(false));
            view.append(&open);
        }
        drop(view);
        let lease = Rc::new(PeekDocument {
            client,
            doc: opened.doc,
        });
        let meta = match opened.first.filter(|info| info.page == page) {
            Some(meta) => Some(meta),
            None => match lease
                .client
                .request_preview_page(&PreviewPageRequest { doc: lease.doc, page }, current)
                .await
            {
                Ok(Reply::Page { value }) => Some(value),
                _ => None,
            },
        };
        let mut proposal = None;
        let mut correction = None;
        if let Some(meta) = meta {
            let params = PreviewActRequest {
                page: Some(page),
                preview: Some(true),
                ..PreviewActRequest::new(lease.doc, Action::Cite)
            };
            match lease.client.request_preview_act(&params, current).await {
                Ok(Reply::Citation { text, revision, label }) => proposal = Some((text, revision, label)),
                Ok(Reply::Effect {
                    value: Effect::Page { problem },
                    ..
                }) => correction = Some(problem),
                _ => {}
            }
            let longest = meta.width.max(meta.height).max(1) as u32;
            let scale = (320_000_000 / longest).clamp(1, 16_000);
            let width = (160 * i64::from(meta.width) / i64::from(longest)).max(1) as i32;
            if passage.first_child().is_none()
                && let Some(preview) = page_widget(&meta, width, scale)
                && let Ok((clip, bytes)) = lease
                    .client
                    .texture_bytes(lease.doc, page, scale, None, false, current)
                    .await
                && preview.show_tile(clip, bytes)
                && let Some(view) = slot.upgrade().filter(|_| current())
            {
                preview.show_marks(Vec::new(), marks);
                let page = gtk::Button::builder()
                    .child(&preview.widget)
                    .css_classes(["flat"])
                    .build();
                page.update_property(&[gtk::accessible::Property::Label(&meta.indicator)]);
                let show = expand.clone();
                page.connect_clicked(move |_| show(false));
                view.append(&page);
                passage.connect_visible_notify(move |passage| page.set_visible(!passage.get_visible()));
            }
        }
        let Some(view) = slot.upgrade().filter(|_| current()) else {
            return;
        };
        if let Some(text) = proposal.as_ref().map(|(text, _, _)| text).or(correction.as_ref()) {
            view.append(
                &gtk::Label::builder()
                    .label(text)
                    .wrap(true)
                    .xalign(0.0)
                    .selectable(true)
                    .build(),
            );
        }
        let controls = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        let failed = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .css_classes(["error"])
            .visible(false)
            .build();
        for (label, action) in [
            ("preview-cite-page", Action::Cite),
            ("preview-open-in", Action::Open),
            ("preview-open-zotero", Action::Zotero),
        ] {
            if matches!(action, Action::Zotero) && !opened.zotero {
                continue;
            }
            let button = gtk::Button::with_label(&word(label));
            let mut revision = None;
            if matches!(action, Action::Cite) {
                button.set_sensitive(opened.reference.is_some());
                if let Some((_, token, label)) = &proposal {
                    button.set_label(label);
                    revision = Some(token.clone());
                } else {
                    let show = expand.clone();
                    button.connect_clicked(move |_| show(true));
                    controls.append(&button);
                    continue;
                }
            }
            let (lease, slot, expand, updated) = (lease.clone(), slot.clone(), expand.clone(), updated.clone());
            let failed = failed.clone();
            button.connect_clicked(move |button| {
                let button = button.downgrade();
                let revision = revision.clone();
                let (lease, slot, expand, updated) = (lease.clone(), slot.clone(), expand.clone(), updated.clone());
                let failed = failed.clone();
                failed.set_visible(false);
                glib::spawn_future_local(async move {
                    let current = || slot.upgrade().is_some_and(|view| view.root().is_some());
                    let reply = lease
                        .client
                        .reader_action(
                            &PreviewActRequest {
                                page: Some(page),
                                revision,
                                ..PreviewActRequest::new(lease.doc, action)
                            },
                            current,
                            updated.as_ref(),
                        )
                        .await;
                    let Some(parent) = slot
                        .upgrade()
                        .and_then(|view| view.root())
                        .and_downcast::<gtk::Window>()
                    else {
                        return;
                    };
                    let effect = match reply {
                        Ok(Reply::Citation { .. }) => return expand(false),
                        Ok(Reply::Effect { value, .. }) => Ok(value),
                        Ok(Reply::Failure { message, .. }) => Err(message),
                        _ => Err(word("picker-native-request-failed")),
                    };
                    match effect {
                        Ok(Effect::Page { .. }) => expand(true),
                        Ok(Effect::Copy { text, html, rtf, .. }) => copy(&parent.clipboard(), &text, html, rtf),
                        Ok(Effect::Uri { uri }) => {
                            gtk::UriLauncher::new(&uri).launch(Some(&parent), gio::Cancellable::NONE, |_| {})
                        }
                        Ok(Effect::None {}) if matches!(action, Action::Zotero) => {
                            if let Some(button) = button.upgrade() {
                                button.set_label(&word("preview-error-unavailable"));
                                button.set_sensitive(false);
                            }
                        }
                        Ok(
                            Effect::Added { .. }
                            | Effect::File { .. }
                            | Effect::None {}
                            | Effect::Print { .. }
                            | Effect::PageText { .. },
                        ) => {}
                        Err(error) if current() => {
                            failed.set_label(&error);
                            failed.set_visible(true);
                            failed.announce(&failed.text(), gtk::AccessibleAnnouncementPriority::Medium);
                        }
                        Err(_) => {}
                    }
                });
            });
            controls.append(&button);
        }
        controls.append(&failed);
        view.append(&controls);
    });
}

fn peek_recovery(slot: glib::WeakRef<gtk::Box>, recovery: PreviewRecovery) -> gtk::Button {
    let button = gtk::Button::with_label(&recovery.label);
    button.connect_clicked(move |_| {
        if let Some(parent) = slot
            .upgrade()
            .and_then(|view| view.root())
            .and_downcast::<gtk::Window>()
        {
            gtk::UriLauncher::new(&recovery.uri).launch(Some(&parent), gio::Cancellable::NONE, |_| {});
        }
    });
    button
}

struct PeekDocument {
    client: Client,
    doc: u64,
}

impl Drop for PeekDocument {
    fn drop(&mut self) {
        let (client, doc) = (self.client.clone(), self.doc);
        glib::spawn_future_local(async move { client.close(doc).await });
    }
}

thread_local! {
    static PREVIEW_KEYS: RefCell<Option<(Vec<Shortcut>, Vec<Command>)>> = const { RefCell::new(None) };
}

/// The Reader's shortcuts and menu commands, which the engine decides.
async fn read_keys(client: &Client) -> (Vec<Shortcut>, Vec<Command>) {
    if let Some(keys) = PREVIEW_KEYS.with(|slot| slot.borrow().clone()) {
        return keys;
    }
    let Ok(Reply::Keys { shortcuts, commands }) =
        client.request_preview_keys(&PreviewCatalogueRequest {}, || true).await
    else {
        return Default::default();
    };
    PREVIEW_KEYS.with(|slot| slot.replace(Some((shortcuts.clone(), commands.clone()))));
    (shortcuts, commands)
}

pub fn append_shortcuts(dialog: &adw::ShortcutsDialog) {
    let dialog = dialog.downgrade();
    glib::spawn_future_local(async move {
        let (shortcuts, _) = read_keys(&Client::standalone()).await;
        let Some(dialog) = dialog.upgrade().filter(|_| !shortcuts.is_empty()) else {
            return;
        };
        let section = adw::ShortcutsSection::new(Some(&word("preview-window")));
        for shortcut in shortcuts {
            if let Some(accelerator) = crate::keys::accelerator(&shortcut.key) {
                section.add(adw::ShortcutsItem::new(&shortcut.title, &accelerator));
            }
        }
        dialog.add(section);
    });
}

/// The keys changed in Settings: the next PDF window asks for them again.
pub fn forget_keys() {
    PREVIEW_KEYS.with(|slot| slot.take());
}

pub fn choose_file(app: &adw::Application) {
    let filter = crate::settings::files_named(&["pdf"]);
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title(word("preview-open"))
        .filters(&filters)
        .build();
    let owner = app.clone();
    dialog.open(app.active_window().as_ref(), gio::Cancellable::NONE, move |chosen| {
        if let Some(path) = chosen.ok().and_then(|file| file.path()) {
            open(
                &owner,
                Client::standalone(),
                PreviewTargetRequest::File {
                    path: path.to_string_lossy().into_owned(),
                },
                None,
                Location::default(),
                |_| {},
            );
        }
    });
}

thread_local! {
    static OPEN_READERS: RefCell<Vec<std::rc::Weak<Reader>>> = const { RefCell::new(Vec::new()) };
}

pub fn picker_changed() {
    OPEN_READERS.with(|readers| {
        for reader in readers.borrow().iter().filter_map(std::rc::Weak::upgrade) {
            if reader.open.get() && reader.client.picker.is_some() {
                reader.refresh_citation();
            }
        }
    });
}

pub fn active_page() -> Option<PickerReaderPage> {
    let reader = find_reader(|reader| reader.window.upgrade().is_some_and(|window| window.is_active()))?;
    reader.doc.get()?;
    let page = reader.page_meta()?.reader?;
    (reader.reference.borrow().as_ref() == Some(&page.item)).then_some(*page)
}

fn find_reader(matches: impl Fn(&Rc<Reader>) -> bool) -> Option<Rc<Reader>> {
    OPEN_READERS.with(|readers| {
        let mut readers = readers.borrow_mut();
        readers.retain(|reader| {
            reader
                .upgrade()
                .is_some_and(|reader| reader.open.get() && reader.window.upgrade().is_some())
        });
        readers.iter().filter_map(std::rc::Weak::upgrade).find(matches)
    })
}

#[derive(Clone, Default)]
pub struct Location {
    pub printed: Option<String>,
    /// The search that found the reference. The PDF opens at its words.
    pub words: Option<String>,
    pub query: Option<String>,
    pub anchor: Option<(u64, PreviewAnchor)>,
    /// Peek has no page field, so the window asks for the number.
    pub asks_page: bool,
}

impl Location {
    fn from_peek(revision: u64, anchor: PreviewAnchor, asks_page: bool) -> Self {
        Self {
            anchor: Some((revision, anchor)),
            asks_page,
            ..Default::default()
        }
    }
}

pub fn open(
    app: &adw::Application,
    client: Client,
    target: PreviewTargetRequest,
    library_file: Option<String>,
    location: Location,
    picker_updated: impl Fn(PreviewNext) + 'static,
) -> tokio::sync::oneshot::Receiver<()> {
    let resolve_before_presenting = find_reader(|_| true).is_some();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .default_width(1000)
        .default_height(780)
        .title(word("preview-window"))
        .build();
    let split = adw::OverlaySplitView::builder()
        .min_sidebar_width(300.0)
        .max_sidebar_width(300.0)
        .show_sidebar(true)
        .build();
    let header = adw::HeaderBar::new();
    let heading = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let title = gtk::Label::builder()
        .label(word("preview-window"))
        .css_classes(["heading"])
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    let byline = gtk::Label::builder()
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["caption", "dim-label"])
        .visible(false)
        .build();
    heading.set_valign(gtk::Align::Center);
    heading.append(&title);
    heading.append(&byline);
    header.set_title_widget(Some(&heading));
    let sidebar = button("sidebar-show-symbolic", "preview-sidebar");
    header.pack_start(&sidebar);
    let back = button("go-previous-symbolic", "preview-back");
    let forward = button("go-next-symbolic", "preview-forward");
    back.set_sensitive(false);
    forward.set_sensitive(false);
    header.pack_start(&back);
    header.pack_start(&forward);
    let cite = gtk::Button::with_label(&word("preview-cite"));
    cite.add_css_class("suggested-action");
    cite.set_sensitive(false);
    let link = gtk::Button::new();
    link.set_visible(false);
    let pages_field = cite::Pages::new(&cite);
    // A narrow window leaves these to the menu, which has them all.
    let tools = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
    let zotero = gtk::Button::with_label(&word("preview-open-zotero"));
    zotero.set_visible(false);
    let share_label = word("preview-share");
    let save = gio::Menu::new();
    save.append(Some(&word("preview-save-as")), Some("share.save-as"));
    let share = adw::SplitButton::builder()
        .icon_name("document-send-symbolic")
        .tooltip_text(&share_label)
        .dropdown_tooltip(word("preview-save-as"))
        .menu_model(&save)
        .css_classes(["flat"])
        .focus_on_click(false)
        .build();
    share
        .upcast_ref::<gtk::Widget>()
        .update_property(&[gtk::accessible::Property::Label(&share_label)]);
    let print = button("document-print-symbolic", "preview-print");
    let find_button = button("edit-find-symbolic", "preview-find");
    find_button.set_sensitive(false);
    let handoff = button("document-open-symbolic", "preview-open-in");
    print.set_sensitive(false);
    handoff.set_sensitive(false);
    tools.append(&handoff);
    tools.append(&print);
    tools.append(&share);
    tools.append(&zotero);
    header.pack_end(&tools);
    header.pack_end(&find_button);

    let contents = column();
    let pages = gtk::StringList::new(&[]);
    let (page_list, thumbnails, page_selection) = page_list(&pages);
    let matches = column();
    let stack = adw::ViewStack::new();
    // Shrinks, so the names never widen the sidebar at the page's cost.
    let switcher = adw::InlineViewSwitcher::builder()
        .stack(&stack)
        .can_shrink(true)
        .build();
    let contents_view = column();
    contents_view.append(&scroller(&contents));
    stack.add_titled(&contents_view, Some("contents"), &word("preview-contents"));
    stack.add_titled(&scroller(&page_list), Some("pages"), &word("preview-pages"));
    let highlights = column();
    let highlight_page = stack.add_titled(&scroller(&highlights), Some("highlights"), &word("preview-highlights"));
    highlight_page.set_visible(false);
    let match_page = stack.add_titled(&scroller(&matches), Some("matches"), &word("preview-matches"));
    match_page.set_visible(false);
    let inferred = gtk::Label::builder()
        .label(word("preview-inferred"))
        .wrap(true)
        .visible(false)
        .css_classes(["caption", "dim-label"])
        .build();
    contents_view.append(&inferred);
    let navigation = column();
    navigation.append(&switcher);
    navigation.append(&stack);
    split.set_sidebar(Some(&navigation));

    let scroll = gtk::ScrolledWindow::builder()
        .accessible_role(gtk::AccessibleRole::Region)
        .focusable(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    let reader_content = column();
    let find_bar = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
    find_bar.set_visible(false);
    let find = gtk::SearchEntry::builder()
        .placeholder_text(word("preview-find-hint"))
        .hexpand(true)
        .build();
    find.update_property(&[gtk::accessible::Property::Label(&word("preview-find-hint"))]);
    let find_count = gtk::Label::builder().wrap(true).build();
    let find_scans = gtk::Button::builder().visible(false).build();
    let searching = gtk::Spinner::new();
    let close_find = button("window-close-symbolic", "reader-close-find");
    let previous = button("go-up-symbolic", "preview-previous-match");
    let next = button("go-down-symbolic", "preview-next-match");
    for control in [
        find.clone().upcast::<gtk::Widget>(),
        searching.clone().upcast(),
        find_count.clone().upcast(),
        find_scans.clone().upcast(),
        previous.clone().upcast(),
        next.clone().upcast(),
        close_find.clone().upcast(),
    ] {
        find_bar.append(&control);
    }
    let status = gtk::Label::builder().wrap(true).visible(false).build();
    let retry_page = gtk::Button::builder()
        .label(word("preview-retry"))
        .halign(gtk::Align::Center)
        .visible(false)
        .build();
    let indicator = gtk::Label::new(Some(&word("preview-loading")));
    let go_to = gtk::Button::builder()
        .child(&indicator)
        .tooltip_text(word("preview-go-to-page"))
        .css_classes(["flat"])
        .build();
    let toolbar = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .halign(gtk::Align::Center)
        .build();
    let previous_page = button("go-up-symbolic", "preview-previous-page");
    let next_page = button("go-down-symbolic", "preview-next-page");
    // One page, or none, has nowhere to go.
    for arrow in [&previous_page, &next_page] {
        go_to.bind_property("visible", arrow, "visible").sync_create().build();
    }
    toolbar.append(&previous_page);
    toolbar.append(&go_to);
    toolbar.append(&next_page);
    toolbar.append(&link);
    let change_selection = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .halign(gtk::Align::Center)
        .visible(false)
        .build();
    for child in [
        toolbar.upcast::<gtk::Widget>(),
        find_bar.clone().upcast(),
        scroll.clone().upcast(),
        retry_page.clone().upcast(),
        change_selection.clone().upcast(),
        pages_field.row.clone().upcast(),
    ] {
        reader_content.append(&child);
    }
    split.set_content(Some(&reader_content));
    let body = adw::ToolbarView::new();
    body.add_top_bar(&header);
    body.add_bottom_bar(&status);
    body.set_content(Some(&split));
    let layout = adw::BreakpointBin::new();
    layout.set_child(Some(&body));
    window.set_content(Some(&layout));
    // Everything that citing needs stays in view down to this size.
    layout.set_size_request(570, 320);
    for (width, collapsed) in [(920.0, false), (650.0, true)] {
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            width,
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&tools, "visible", Some(&false.to_value()));
        if collapsed {
            // Four letters of a title say nothing, and the window list has it whole.
            narrow.add_setter(&header, "show-title", Some(&false.to_value()));
            narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        }
        layout.add_breakpoint(narrow);
    }
    let reader = Rc::new(Reader {
        client,
        window: window.downgrade(),
        close_handler: Cell::new(None),
        handle_key: RefCell::default(),
        reference: RefCell::default(),
        title,
        byline,
        change_selection,
        split,
        scroll,
        strip: gtk::Fixed::new(),
        flow: RefCell::default(),
        jump: Cell::new(None),
        contents,
        pages,
        page_list: page_list.clone(),
        page_selection,
        thumbnails: tokio::sync::Semaphore::new(2),
        indicator,
        announced_page: Cell::default(),
        status,
        retry_page: retry_page.clone(),
        page_error: Cell::new(None),
        cite,
        can_cite: Cell::default(),
        link,
        linking: Cell::new(false),
        reading: tokio::sync::watch::Sender::new(0),
        review: glib::WeakRef::new(),
        print: print.clone(),
        handoff: handoff.clone(),
        zotero,
        back,
        forward,
        stack,
        match_page,
        inferred,
        position: go_to.clone(),
        find_button: find_button.clone(),
        find_bar,
        find,
        find_count,
        find_scans,
        searching,
        highlights,
        highlight_page,
        matches,
        current_hit: Cell::new(None),
        incomplete: RefCell::default(),
        anchor_hit: RefCell::default(),
        anchored_query: RefCell::default(),
        hits: RefCell::default(),
        saved: RefCell::default(),
        find_revision: Cell::new(0),
        shortcuts: RefCell::default(),
        commands: RefCell::default(),
        scroll_revision: Cell::new(0),
        scale_y: Cell::new(0.0),
        resize_revision: Cell::new(0),
        tile_generation: Cell::new(0),
        open: Cell::new(true),
        doc: Cell::new(None),
        page_count: Cell::new(0),
        place: Cell::new(PreviewPlace { page: 1, y: 0 }),
        page_revision: Cell::new(0),
        manual_width: Cell::new(None),
        selection: RefCell::default(),
        history: RefCell::default(),
        picker_updated: Box::new(picker_updated),
        identity: RefCell::default(),
        follow_generation: Cell::new(0),
        pages_field,
        page_dialog: glib::WeakRef::new(),
    });
    OPEN_READERS.with(|readers| readers.borrow_mut().push(Rc::downgrade(&reader)));
    window.connect_is_active_notify(|window| {
        if !window.is_active() {
            return;
        }
        let Some(reader) = find_reader(|reader| reader.window.upgrade().as_ref() == Some(window)) else {
            return;
        };
        reader.refresh_citation();
    });
    let weak = Rc::downgrade(&reader);
    thumbnails.connect_bind(move |_, object| {
        if let Some(reader) = weak.upgrade()
            && let Some(item) = object.downcast_ref::<gtk::ListItem>()
        {
            reader.thumbnail(item);
        }
    });
    let weak = Rc::downgrade(&reader);
    page_list.connect_activate(move |_, index| {
        if let Some(reader) = weak.upgrade() {
            reader.navigate(PreviewPlace { page: index + 1, y: 0 }, true);
            reader.scroll.grab_focus();
        }
    });
    reader.connect(sidebar, |reader| {
        reader.split.set_show_sidebar(!reader.split.shows_sidebar())
    });
    reader.connect(reader.back.clone(), |reader| reader.history(true));
    reader.connect(reader.forward.clone(), |reader| reader.history(false));
    reader.connect(reader.link.clone(), |reader| reader.act(Action::LinkReference));
    reader.connect(reader.cite.clone(), |reader| reader.act(Action::Cite));
    reader.setup_pages();
    reader.connect(reader.zotero.clone(), |reader| reader.act(Action::Zotero));
    let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").build();
    menu.update_property(&[gtk::accessible::Property::Label(&word("preview-window"))]);
    let weak = Rc::downgrade(&reader);
    menu.set_create_popup_func(move |button| {
        if let Some(reader) = weak.upgrade() {
            button.set_menu_model(Some(&reader.command_menu()));
            if let Some(menu) = button.popover() {
                menu.connect_map(|menu| crate::name_menu_items(menu.upcast_ref()));
            }
        }
    });
    header.pack_end(&menu);
    let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let weak = Rc::downgrade(&reader);
    secondary.connect_pressed(move |gesture, _, x, y| {
        if let Some(reader) = weak.upgrade() {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            reader.show_commands(x, y);
        }
    });
    reader.scroll.add_controller(secondary);
    let commands = gio::SimpleActionGroup::new();
    let save_as = gio::SimpleAction::new("save-as", None);
    let weak = Rc::downgrade(&reader);
    save_as.connect_activate(move |_, _| {
        if let Some(reader) = weak.upgrade() {
            reader.press(Action::Share, Origin::SaveAs);
        }
    });
    commands.add_action(&save_as);
    if let Some(window) = reader.window.upgrade() {
        window.insert_action_group("share", Some(&commands));
    }
    let weak = Rc::downgrade(&reader);
    share.connect_clicked(move |_| {
        if let Some(reader) = weak.upgrade() {
            reader.act(Action::Share);
        }
    });
    reader.connect(print, |reader| reader.print());
    reader.connect(find_button, |reader| reader.show_find());
    reader.connect(go_to, |reader| reader.go_to_page());
    reader.connect(retry_page, |reader| {
        let Some(page) = reader.page_error.get() else { return };
        reader.flow.borrow_mut().failed.remove(&page);
        reader.materialize();
        reader.schedule_tiles();
    });
    reader.connect(handoff, |reader| reader.act(Action::Open));
    reader.connect(previous, |reader| reader.step_match(-1));
    reader.connect(next, |reader| reader.step_match(1));
    reader.connect(close_find, |reader| reader.close_find());
    reader.connect(reader.find_scans.clone(), |reader| {
        reader.find_matches(reader.find.text().into(), true);
    });
    reader.connect(previous_page, |reader| reader.step_page(-1));
    reader.connect(next_page, |reader| reader.step_page(1));
    for (key, action) in [
        ("preview-copy-selection", Action::Copy),
        ("preview-cite-selection", Action::CiteSelection),
        ("preview-share", Action::Share),
    ] {
        let button = gtk::Button::with_label(&word(key));
        reader.connect(button.clone(), move |reader| reader.press(action, Origin::Selection));
        reader.change_selection.append(&button);
    }
    Reader::setup_keys(&reader, &body);
    let keys = reader.clone();
    glib::spawn_future_local(async move {
        let (shortcuts, commands) = read_keys(&keys.client).await;
        keys.shortcuts.replace(shortcuts);
        keys.commands.replace(commands);
    });
    let weak = Rc::downgrade(&reader);
    reader.scroll.vadjustment().connect_value_changed(move |_| {
        if let Some(reader) = weak.upgrade() {
            reader.scroll_changed();
        }
    });
    let weak = Rc::downgrade(&reader);
    reader.scroll.vadjustment().connect_page_size_notify(move |_| {
        if let Some(reader) = weak.upgrade().filter(|reader| !reader.flow.borrow().heights.is_empty()) {
            reader.materialize();
            reader.schedule_tiles();
        }
    });
    let weak = Rc::downgrade(&reader);
    let horizontal = weak.clone();
    reader.scroll.hadjustment().connect_value_changed(move |_| {
        if let Some(reader) = horizontal.upgrade() {
            reader.schedule_tiles();
        }
    });
    reader.scroll.hadjustment().connect_page_size_notify(move |_| {
        if let Some(reader) = weak.upgrade() {
            reader.resize();
        }
    });
    let weak = Rc::downgrade(&reader);
    reader.scroll.connect_scale_factor_notify(move |_| {
        if let Some(reader) = weak.upgrade() {
            reader.resize();
        }
    });
    let weak = Rc::downgrade(&reader);
    reader.find.connect_search_changed(move |entry| {
        if let Some(reader) = weak.upgrade() {
            reader.find_matches(entry.text().into(), false);
        }
    });
    let weak = Rc::downgrade(&reader);
    reader.find.connect_activate(move |_| {
        if let Some(reader) = weak.upgrade() {
            reader.step_match(1);
        }
    });
    reader.attach(&window);
    if !resolve_before_presenting {
        window.present();
    }
    // A picker Read task completes only when the document is open. Dropping
    // the sender on cancellation or failure reports that it did not open.
    let (ready, opened) = tokio::sync::oneshot::channel();
    reader.load(target, library_file, location, Some(ready));
    opened
}

impl Reader {
    fn attach(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        self.window.set(Some(window));
        let alive = self.clone();
        let handler = window.connect_close_request(move |_| {
            if alive.linking.get()
                && let Some(dialog) = alive.window.upgrade().and_then(|w| w.visible_dialog())
            {
                dialog.force_close();
            }
            alive.stop();
            if let Some(doc) = alive.doc.take() {
                let client = alive.client.clone();
                let place = alive.place.get();
                glib::spawn_future_local(async move {
                    let _ = client
                        .request_preview_place(
                            &PreviewPlaceRequest {
                                doc,
                                page: place.page,
                                y: Some(place.y),
                            },
                            || true,
                        )
                        .await;
                    client.close(doc).await;
                });
            }
            glib::Propagation::Proceed
        });
        self.close_handler.set(Some(handler));
    }

    fn detach(&self, window: &adw::ApplicationWindow) {
        if let Some(handler) = self.close_handler.take() {
            window.disconnect(handler);
        }
        self.window.set(None);
    }

    fn load(
        self: &Rc<Self>,
        target: PreviewTargetRequest,
        library_file: Option<String>,
        location: Location,
        ready: Option<tokio::sync::oneshot::Sender<()>>,
    ) {
        self.indicator.set_text(&word("preview-loading"));
        self.scroll.set_child(gtk::Widget::NONE);
        let Some(mut candidate) = self.window.upgrade() else {
            return;
        };
        let reader = self.clone();
        glib::spawn_future_local(async move {
            // A quotation is consumed on the first request. Never retain it for retry or Recents.
            let quote = matches!(target, PreviewTargetRequest::Quote { .. });
            let reusable = (!quote).then(|| target.clone());
            let result = reader
                .client
                .request_preview_open(
                    &PreviewOpenRequest {
                        target,
                        library_file: library_file.clone(),
                        printed: location.printed.clone(),
                        words: location.words.clone(),
                        peek: location.anchor.as_ref().map(|a| a.0),
                        handoff: location.anchor.as_ref().map(|a| a.1.clone()),
                    },
                    || reader.open.get(),
                )
                .await;
            let opened = match result {
                Ok(Reply::Open { value }) => *value,
                other => {
                    if reader.open.get() {
                        let (message, recovery, retry) = match other {
                            Ok(Reply::Failure {
                                message,
                                recovery,
                                retry,
                                ..
                            }) => (message, recovery, retry),
                            _ => (word("picker-native-request-failed"), None, false),
                        };
                        reader.open_error(&message, recovery, retry && !quote, move |reader| {
                            if let Some(target) = &reusable {
                                reader.load(target.clone(), library_file.clone(), location.clone(), None);
                            }
                        });
                    }
                    return;
                }
            };
            if !reader.open.get() {
                reader.client.close(opened.doc).await;
                return;
            }
            if let Some(existing) = find_reader(|existing| {
                !Rc::ptr_eq(existing, &reader) && existing.identity.borrow().as_ref() == Some(&opened.identity)
            }) && let Some(window) = existing.window.upgrade()
            {
                if quote
                    || !existing.client.current()
                    || existing.handle_key.borrow().as_ref() != Some(&opened.handle_key)
                    || (reader.client.picker.is_some() && reader.client.picker != existing.client.picker)
                {
                    // Keep the window, but take the controls and document owned by the new connection.
                    existing.stop();
                    if let Some(dialog) = existing.page_dialog.upgrade() {
                        dialog.close();
                    }
                    existing.detach(&window);
                    if let Some(doc) = existing.doc.take() {
                        let client = existing.client.clone();
                        glib::spawn_future_local(async move { client.close(doc).await });
                    }
                    let layout = candidate.content();
                    reader.detach(&candidate);
                    candidate.set_content(gtk::Widget::NONE);
                    candidate.destroy();
                    window.set_content(layout.as_ref());
                    reader.attach(&window);
                    candidate = window;
                } else {
                    reader.open.set(false);
                    candidate.destroy();
                    window.present();
                    if location.anchor.is_some() || location.printed.is_some() || opened.anchor.hit.is_some() {
                        if let Some(found) = opened.choose {
                            existing.choose_page(found);
                        } else {
                            existing.navigate(opened.anchor.place, true);
                        }
                    }
                    existing.focus_request(location, opened.anchor, opened.passage);
                    if let Some(ready) = ready {
                        let _ = ready.send(());
                    }
                    reader.client.close(opened.doc).await;
                    return;
                }
            }
            reader.handle_key.replace(Some(opened.handle_key));
            reader.identity.replace(Some(opened.identity));
            if let Some(target) = reusable {
                crate::tray::remember_preview(opened.title.clone(), target, library_file);
            }
            reader.doc.set(Some(opened.doc));
            reader.reference.replace(opened.reference.clone());
            reader.find_button.set_sensitive(true);
            reader.page_count.set(opened.pages);
            reader.show_reference(
                &opened.title,
                opened.authors,
                opened.year,
                opened.cite_enabled,
                opened.zotero,
            );
            reader.link.set_visible(opened.link_label.is_some());
            reader.pages_field.row.set_visible(true);
            reader.resize();
            reader.position.set_visible(opened.pages > 1);
            // Over a narrow window it would cover the page.
            reader.split.set_show_sidebar(!reader.split.is_collapsed());
            reader.refresh_citation();
            candidate.present();
            reader.print.set_sensitive(true);
            reader.handoff.set_sensitive(true);
            reader.populate_pages();
            reader.scroll.set_child(Some(&reader.strip));
            reader.reset_flow(opened.anchor.place);
            reader.populate_contents();
            // Return cites while the page has the keyboard, so the page starts with it.
            reader.scroll.grab_focus();
            reader.saved.borrow_mut().clear();
            reader.show_highlights(opened.doc);
            if let Some(label) = opened.link_label {
                reader.link.set_label(&label);
                reader.act(Action::RestoreLink);
            }
            if let Some(found) = opened.choose {
                reader.choose_page(found);
            }
            reader.focus_request(location, opened.anchor, opened.passage);
            if let Some(ready) = ready {
                let _ = ready.send(());
            }
        });
    }

    fn focus_request(self: &Rc<Self>, location: Location, anchor: PreviewAnchor, passage: Option<String>) {
        if location.anchor.is_some() {
            self.follow_generation.set(self.follow_generation.get() + 1);
            if let Some(dialog) = self.page_dialog.upgrade() {
                dialog.close();
            }
        }
        for said in [&anchor.quote, &passage].into_iter().flatten() {
            self.say(said);
        }
        if location.anchor.is_some() || anchor.hit.is_some() {
            self.anchor_hit.replace(anchor.hit);
            self.draw_marks();
        }
        if let Some(query) = location.query {
            if location.anchor.is_some() {
                self.anchored_query.replace(Some(query.clone()));
            }
            self.start_query(&query);
        }
        if location.asks_page {
            if self.selection.borrow().value().is_some() || self.selection.borrow().blocked() {
                self.clear_selection();
            }
            self.ask_pages(&passage.unwrap_or_else(|| word("reader-printed-tip")), false, false);
        }
    }

    fn go_to_page(self: &Rc<Self>) {
        let (Some(doc), Some(window)) = (self.doc.get(), self.window.upgrade()) else {
            return;
        };
        let title = word("preview-go-to-page");
        let detail = self
            .page_meta()
            .map(|meta| format!("{} {}", meta.indicator, meta.description));
        let dialog = adw::AlertDialog::new(Some(&title), detail.as_deref());
        dialog.add_response("cancel", &word("home-cancel"));
        dialog.add_response("go", &title);
        dialog.set_close_response("cancel");
        dialog.set_default_response(Some("go"));
        let field_label = word("reader-printed-page");
        let entry = gtk::Entry::builder()
            .placeholder_text(&field_label)
            .activates_default(true)
            .max_length(128)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(&field_label)]);
        dialog.set_extra_child(Some(&entry));
        AdwDialogExt::set_focus(&dialog, Some(&entry));
        self.page_dialog.set(Some(&dialog));
        let reader = self.clone();
        glib::spawn_future_local(async move {
            if dialog.choose_future(Some(&window)).await != "go" {
                return;
            }
            let label = entry.text().trim().to_owned();
            if label.is_empty() {
                return;
            }
            let generation = reader.follow_generation.get() + 1;
            reader.follow_generation.set(generation);
            let current = || reader.open.get() && reader.follow_generation.get() == generation;
            let request = PreviewGoToRequest { doc, printed: label };
            let result = reader.client.request_preview_go_to(&request, current).await;
            if !current() {
                return;
            }
            match result {
                Ok(Reply::GoTo {
                    value: PreviewGoTo::Page { page },
                }) => reader.navigate(PreviewPlace { page, y: 0 }, true),
                Ok(Reply::GoTo {
                    value: PreviewGoTo::Choose { value },
                }) => reader.choose_page(value),
                _ => reader.say(&word("picker-native-request-failed")),
            }
        });
    }

    /// The number asked for is on no page or on several.
    fn choose_page(self: &Rc<Self>, found: PreviewPageChoices) {
        if found.choices.is_empty() {
            self.say(&found.message);
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let title = word("preview-go-to-page");
        let choices = adw::AlertDialog::new(Some(&title), Some(&found.message));
        choices.add_response("cancel", &word("home-cancel"));
        choices.set_close_response("cancel");
        let list = column();
        for choice in found.choices {
            let button = gtk::Button::with_label(&choice.label);
            let dialog = choices.downgrade();
            self.connect(button.clone(), move |reader| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.close();
                }
                reader.navigate(
                    PreviewPlace {
                        page: choice.page,
                        y: 0,
                    },
                    true,
                );
            });
            list.append(&button);
        }
        choices.set_extra_child(Some(&scroller(&list)));
        self.page_dialog.set(Some(&choices));
        choices.present(Some(&window));
    }

    fn start_query(self: &Rc<Self>, query: &str) {
        self.show_find();
        if self.find.text() == query {
            self.find_matches(query.to_owned(), false);
        } else {
            self.find.set_text(query);
        }
    }

    fn open_error(
        self: &Rc<Self>,
        message: &str,
        recovery: Option<PreviewRecovery>,
        can_retry: bool,
        retry: impl Fn(&Rc<Self>) + 'static,
    ) {
        if let Some(window) = self.window.upgrade().filter(|window| !window.is_visible()) {
            window.present();
        }
        self.position.set_visible(false);
        self.split.set_show_sidebar(false);
        let state = adw::StatusPage::builder()
            .title(message)
            .icon_name("document-open-symbolic")
            .build();
        let actions = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        state.set_child(Some(&actions));
        if can_retry {
            let button = gtk::Button::with_label(&word("preview-try-again"));
            button.set_halign(gtk::Align::Center);
            self.connect(button.clone(), retry);
            actions.append(&button);
        }
        if let Some(recovery) = recovery {
            let button = gtk::Button::with_label(&recovery.label);
            button.set_halign(gtk::Align::Center);
            self.connect(button.clone(), move |reader| {
                if let Some(window) = reader.window.upgrade() {
                    gtk::UriLauncher::new(&recovery.uri).launch(Some(&window), gio::Cancellable::NONE, |_| {});
                }
            });
            actions.append(&button);
        }
        self.scroll.set_child(Some(&state));
    }

    fn connect(self: &Rc<Self>, button: gtk::Button, click: impl Fn(&Rc<Self>) + 'static) {
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(reader) = weak.upgrade() {
                click(&reader);
            }
        });
    }

    /// What was marked where the reference is kept. Zotero can be slow or
    /// closed, and the PDF reads the same without it.
    fn show_highlights(self: &Rc<Self>, doc: u64) {
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || reader.open.get() && reader.doc.get() == Some(doc);
            let reply = reader
                .client
                .request_preview_highlights(&PreviewDocRequest { doc }, current)
                .await;
            if let Ok(Reply::Highlights { value }) = reply
                && current()
            {
                reader.list_highlights(&value.highlights);
                reader.saved.replace(value.highlights);
                reader.draw_marks();
            }
        });
    }

    fn list_highlights(self: &Rc<Self>, marks: &[ibis_core::contract::preview::PreviewHighlight]) {
        while let Some(child) = self.highlights.first_child() {
            self.highlights.remove(&child);
        }
        for mark in marks {
            let lines = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
            let title = gtk::Label::builder().label(&mark.title).xalign(0.0).wrap(true).build();
            lines.append(&title);
            if let Some(detail) = &mark.detail {
                let detail = gtk::Label::builder()
                    .label(detail)
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["caption", "dim-label"])
                    .build();
                lines.append(&detail);
            }
            let entry = gtk::Button::builder().child(&lines).css_classes(["flat"]).build();
            match mark.place {
                Some(place) => {
                    self.connect(entry.clone(), move |reader| {
                        reader.navigate(place, true);
                        reader.scroll.grab_focus();
                    });
                }
                None => entry.set_sensitive(false),
            }
            self.highlights.append(&entry);
        }
        if marks.is_empty() && self.stack.visible_child_name().as_deref() == Some("highlights") {
            self.stack.set_visible_child_name("pages");
        }
        self.highlight_page.set_visible(!marks.is_empty());
    }

    /// The engine's command list as a GTK menu, with what this PDF and selection allow.
    fn command_menu(self: &Rc<Self>) -> gio::Menu {
        let menu = gio::Menu::new();
        let actions = gio::SimpleActionGroup::new();
        let (passage, document) = (gio::Menu::new(), gio::Menu::new());
        let go = gio::SimpleAction::new("page", None);
        let weak = Rc::downgrade(self);
        go.connect_activate(move |_, _| {
            if let Some(reader) = weak.upgrade() {
                reader.go_to_page();
            }
        });
        actions.add_action(&go);
        document.append(Some(&word("preview-go-to-page")), Some("reader.page"));
        for (index, command) in self.commands.borrow().iter().enumerate() {
            if command.needs == Needs::Zotero && !self.zotero.get_visible()
                || command.needs == Needs::Picker && !self.page_meta().is_some_and(|page| page.adds)
            {
                continue;
            }
            let allowed = self.selection.borrow().allows(command, self.can_cite.get());
            let origin = match command.needs {
                Needs::Selection | Needs::Text => Origin::Selection,
                _ => Origin::Bar,
            };
            let action = gio::SimpleAction::new(&format!("command{index}"), None);
            action.set_enabled(allowed && self.doc.get().is_some());
            let (weak, run) = (Rc::downgrade(self), command.action);
            action.connect_activate(move |_, _| {
                if let Some(reader) = weak.upgrade() {
                    match run {
                        Action::Print => reader.print(),
                        action => reader.press(action, origin),
                    }
                }
            });
            actions.add_action(&action);
            let section = match command.needs {
                Needs::Selection | Needs::Text => &passage,
                Needs::Page | Needs::Zotero | Needs::Picker => &document,
            };
            section.append(Some(&command.title), Some(&format!("reader.command{index}")));
            // The bar's Share button has it beside it, but a narrow window has no such button.
            if matches!(command.action, Action::Share) {
                section.append(Some(&word("preview-save-as")), Some("share.save-as"));
            }
        }
        menu.append_section(None, &passage);
        menu.append_section(None, &document);
        if let Some(window) = self.window.upgrade() {
            window.insert_action_group("reader", Some(&actions));
        }
        menu
    }

    fn show_commands(self: &Rc<Self>, x: f64, y: f64) {
        if self.doc.get().is_none() || self.commands.borrow().is_empty() {
            return;
        }
        let popover = gtk::PopoverMenu::from_model(Some(&self.command_menu()));
        // A scrolled window redirects arrow-key focus to its content. Keep the
        // menu beside it so Down and Return stay with the menu.
        let Some(parent) = self.scroll.parent() else {
            return;
        };
        let bounds = self.scroll.allocation();
        let x = x + f64::from(bounds.x());
        let y = y + f64::from(bounds.y());
        popover.set_parent(&parent);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        popover.connect_map(|menu| crate::name_menu_items(menu.upcast_ref()));
        let focus = self
            .window
            .upgrade()
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
            .map(|widget| widget.downgrade());
        // The chosen command runs after the menu closes, so it leaves on the next turn.
        popover.connect_closed(move |popover| {
            if let Some(widget) = focus.as_ref().and_then(|widget| widget.upgrade()) {
                widget.grab_focus();
            }
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    fn typing(&self) -> bool {
        let window = self.window.upgrade();
        window
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
            .is_some_and(|focus| focus.is::<gtk::Text>() || focus.is::<gtk::TextView>())
    }

    fn setup_keys(reader: &Rc<Self>, body: &adw::ToolbarView) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        // GTK reports a held key as new presses. One press of Return cites once.
        let held = Rc::new(Cell::new(false));
        let released = held.clone();
        key.connect_key_released(move |_, key, _, _| {
            if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                released.set(false);
            }
        });
        let weak = Rc::downgrade(reader);
        key.connect_key_pressed(move |_, key, code, modifiers| {
            use gdk::{Key, ModifierType as Mod};
            let key = crate::keys::latin(key, code, modifiers);
            let repeated = matches!(key, Key::Return | Key::KP_Enter) && held.replace(true);
            let Some(reader) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if reader
                .window
                .upgrade()
                .is_some_and(|window| window.visible_dialog().is_some())
            {
                return glib::Propagation::Proceed;
            }
            if repeated && reader.editing_page() {
                return glib::Propagation::Stop;
            }
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            let chord = crate::keys::binding(key, modifiers);
            let pressed = ibis_engine::keys::Binding::parse(&chord);
            let command = reader
                .shortcuts
                .borrow()
                .iter()
                .find(|shortcut| {
                    shortcut.id != "open-preview" && Some(ibis_engine::keys::Binding::from(&shortcut.key)) == pressed
                })
                .map(|shortcut| shortcut.id.clone());
            match command.as_deref() {
                Some("find") => reader.show_find(),
                Some("next-match") => reader.step_match(1),
                Some("previous-match") => reader.step_match(-1),
                Some("go-to-page") => reader.go_to_page(),
                Some("zoom-in") => reader.zoom(1.25),
                Some("zoom-out") => reader.zoom(0.8),
                Some("zoom-reset") => {
                    reader.manual_width.set(None);
                    reader.reset_flow(reader.place.get());
                }
                // A field, button or list with the keyboard keeps its own Return.
                Some("cite-page") if reader.scroll.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) => {
                    if !repeated {
                        reader.act(Action::Cite)
                    }
                }
                // Without a picker, or in Find, the key does what it does there.
                Some("add-page")
                    if (reader.editing_page()
                        || reader.scroll.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN))
                        && reader.page_meta().is_some_and(|page| page.adds) =>
                {
                    if !repeated {
                        reader.act(Action::Add)
                    }
                }
                Some("cite-through-page") if reader.can_cite.get() => {
                    if !repeated {
                        reader.act(Action::CiteThrough)
                    }
                }
                Some("sidebar") => reader.split.set_show_sidebar(!reader.split.shows_sidebar()),
                Some("print") if reader.print.is_sensitive() => reader.print(),
                Some("back") => reader.history(true),
                Some("forward") => reader.history(false),
                _ => match (key, modifiers) {
                    (Key::Up, Mod::ALT_MASK) => reader.step_page(-1),
                    (Key::Down, Mod::ALT_MASK) => reader.step_page(1),
                    (Key::Escape, m) if m.is_empty() && reader.selection.borrow().dragging().is_some() => {
                        reader.clear_selection();
                    }
                    (Key::Escape, m) if m.is_empty() && reader.dismiss_pages() => {
                        reader.scroll.grab_focus();
                    }
                    (Key::Escape, m) if m.is_empty() && reader.find_bar.is_visible() => {
                        reader.close_find();
                    }
                    (Key::Menu, _) | (Key::F10, Mod::SHIFT_MASK) => {
                        reader.show_commands(f64::from(reader.scroll.width()) / 2.0, f64::from(design::GAP_RELATED));
                    }
                    // A field with the keyboard copies its own words.
                    (Key::c, Mod::CONTROL_MASK)
                        if !reader.typing()
                            && (reader.selection.borrow().pending() || reader.selection.borrow().value().is_some()) =>
                    {
                        reader.act(Action::Copy)
                    }
                    _ => return glib::Propagation::Proceed,
                },
            }
            glib::Propagation::Stop
        });
        body.add_controller(key);
        let scroll = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(reader);
        scroll.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(reader) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let adjustment = reader.scroll.vadjustment();
            let down = adjustment.value() >= adjustment.upper() - adjustment.page_size() - 1.0;
            let up = adjustment.value() <= adjustment.lower() + 1.0;
            match key {
                gdk::Key::Page_Down | gdk::Key::space if down && !modifiers.contains(gdk::ModifierType::SHIFT_MASK) => {
                    reader.step_page(1)
                }
                gdk::Key::Page_Up if up => reader.step_page(-1),
                gdk::Key::Home if modifiers.contains(gdk::ModifierType::CONTROL_MASK) => {
                    reader.navigate(PreviewPlace { page: 1, y: 0 }, true)
                }
                gdk::Key::End if modifiers.contains(gdk::ModifierType::CONTROL_MASK) => reader.navigate(
                    PreviewPlace {
                        page: reader.page_count.get(),
                        y: 0,
                    },
                    true,
                ),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        reader.scroll.add_controller(scroll);
    }

    fn populate_pages(&self) {
        let labels: Vec<_> = (1..=self.page_count.get())
            .map(|page| word_with("preview-pdf-page", &[("page", &page.to_string())]))
            .collect();
        let labels: Vec<_> = labels.iter().map(String::as_str).collect();
        self.pages.splice(0, 0, &labels);
    }

    fn thumbnail(self: &Rc<Self>, item: &gtk::ListItem) {
        let Some(doc) = self.doc.get() else { return };
        let Some(bound) = item.item() else { return };
        let Some(cell) = item.child().and_downcast::<gtk::Box>() else {
            return;
        };
        let Some(image) = cell.first_child().and_downcast::<gtk::Picture>() else {
            return;
        };
        let Some(label) = cell.last_child().and_downcast::<gtk::Label>() else {
            return;
        };
        let Some(text) = bound.downcast_ref::<gtk::StringObject>() else {
            return;
        };
        label.set_text(&text.string());
        image.set_paintable(gdk::Paintable::NONE);
        let number = item.position().saturating_add(1);
        let item = item.downgrade();
        let image = image.downgrade();
        let label = label.downgrade();
        let reader = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(std::time::Duration::from_millis(70)).await;
            let current = || {
                reader.open.get()
                    && item.upgrade().is_some_and(|item| {
                        item.position().saturating_add(1) == number && item.item().as_ref() == Some(&bound)
                    })
            };
            if !current() {
                return;
            }
            let Ok(_permit) = reader.thumbnails.acquire().await else {
                return;
            };
            let Ok(Reply::Page { value: meta }) = reader
                .client
                .request_preview_page(&PreviewPageRequest { doc, page: number }, current)
                .await
            else {
                return;
            };
            // Before the picture: the number may change while that draws.
            if current()
                && let Some(label) = label.upgrade()
            {
                label.set_text(&short_label(&meta));
            }
            let longest = meta.width.max(meta.height).max(1) as u32;
            let scale = (144_000_000 / longest).clamp(1, 16_000);
            let tile = reader
                .client
                .texture_bytes(doc, number, scale, None, true, current)
                .await;
            if current()
                && let Some(image) = image.upgrade()
                && let Ok((clip, bytes)) = tile
                && let Some(texture) = crate::preview_page::texture(clip, bytes)
            {
                image.set_paintable(Some(&texture));
            }
        });
    }

    fn populate_contents(self: &Rc<Self>) {
        let Some(doc) = self.doc.get() else { return };
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let Ok(Reply::Outline { value: outline }) = reader
                .client
                .request_preview_outline(&PreviewDocRequest { doc }, || reader.open.get())
                .await
            else {
                return;
            };
            reader
                .inferred
                .set_visible(outline.inferred && !outline.entries.is_empty());
            if outline.entries.is_empty() && reader.stack.visible_child_name().as_deref() == Some("contents") {
                reader.stack.set_visible_child_name("pages");
            }
            for item in outline.entries {
                let title = gtk::Label::builder().label(&item.title).xalign(0.0).wrap(true).build();
                let entry = gtk::Button::builder().child(&title).css_classes(["flat"]).build();
                entry.set_tooltip_text(Some(&item.title));
                entry.update_property(&[gtk::accessible::Property::Label(&item.title)]);
                entry.set_margin_start(16 + item.level.saturating_sub(1).min(7) as i32 * 9);
                reader.connect(entry.clone(), move |reader| {
                    reader.navigate(item.place, true);
                    reader.scroll.grab_focus();
                });
                reader.contents.append(&entry);
            }
        });
    }

    fn navigate(self: &Rc<Self>, place: PreviewPlace, record_history: bool) {
        if self.doc.get().is_none() || !(1..=self.page_count.get()).contains(&place.page) {
            return;
        }
        let previous = self.place.get();
        if record_history && previous != place {
            let (back, forward) = &mut *self.history.borrow_mut();
            back.push(previous);
            forward.clear();
        }
        let (back, forward) = &*self.history.borrow();
        self.back.set_sensitive(!back.is_empty());
        self.forward.set_sensitive(!forward.is_empty());
        self.jump.set(Some(place));
        self.activate_place(place);
        self.materialize();
        self.apply_jump();
    }

    fn activate_place(self: &Rc<Self>, place: PreviewPlace) {
        let previous = self.place.replace(place);
        self.page_selection.set_selected(place.page.saturating_sub(1));
        if previous.page != place.page {
            self.page_list
                .scroll_to(place.page.saturating_sub(1), gtk::ListScrollFlags::NONE, None);
            self.page_revision.set(self.page_revision.get() + 1);
            self.cancel_reading();
            if !self.selection.borrow().blocked() {
                self.say("");
            }
        }
        let page = self.flow.borrow().loaded.get(&place.page).cloned();
        if let Some(slot) = page {
            self.scale_y.set(slot.points_to_pixels);
            let index = place.page.to_string();
            let count = self.page_count.get().to_string();
            let args = [("index", index.as_str()), ("count", count.as_str())];
            self.indicator.set_label(&word_with("preview-find-count", &args));
            self.position
                .update_property(&[gtk::accessible::Property::Label(&word_with("reader-page-of", &args))]);
            self.indicator.set_tooltip_text(Some(&slot.meta.borrow().description));
            if self.announced_page.replace(place.page) != place.page {
                self.indicator
                    .announce(&slot.meta.borrow().indicator, gtk::AccessibleAnnouncementPriority::Low);
            }
            self.load_text(place.page, &slot);
        } else {
            self.scale_y.set(0.0);
            self.indicator.set_label(&word("preview-page-loading"));
        }
        self.fill_pages();
        self.remember_scroll(place.y);
    }

    fn scroll_changed(self: &Rc<Self>) {
        if self.jump.get().is_some() || self.doc.get().is_none() {
            return;
        }
        let adjustment = self.scroll.vadjustment();
        let top = adjustment.value();
        let flow = self.flow.borrow();
        let physical = flow.page_at(top + (adjustment.page_size() / 6.0).clamp(1.0, 100.0));
        let y = ((top - flow.top(physical)) / flow.points_to_pixels(physical)).max(0.0) as i32;
        drop(flow);
        if physical != self.place.get().page {
            self.activate_place(PreviewPlace { page: physical, y });
            self.materialize();
        }
        self.remember_scroll(y);
        self.schedule_tiles();
    }

    fn reset_flow(self: &Rc<Self>, place: PreviewPlace) {
        let width = page_width(self.scroll.width(), self.manual_width.get());
        let viewport = self.scroll.width().max(300);
        let old = std::mem::take(&mut *self.flow.borrow_mut());
        for slot in old.loaded.values() {
            self.strip.remove(&slot.page.widget);
        }
        let mut flow = self.flow.borrow_mut();
        let epoch = old.epoch + 1;
        self.page_revision.set(self.page_revision.get() + 1);
        let default_height = f64::from(width) * 1.3 + PAGE_GAP;
        *flow = Flow {
            epoch,
            width,
            viewport,
            heights: vec![default_height; self.page_count.get() as usize],
            ..Flow::default()
        };
        drop(flow);
        self.layout_strip();
        self.navigate(place, false);
    }

    fn layout_strip(&self) {
        let flow = self.flow.borrow();
        let width = (flow.width + 2 * READER_PAGE_MARGIN as i32).max(flow.viewport);
        let height = flow.heights.iter().sum::<f64>().ceil() as i32;
        self.strip.set_size_request(width, height);
        let x = f64::from(width - flow.width) / 2.0;
        for (number, slot) in &flow.loaded {
            if slot.page.widget.parent().is_none() {
                self.strip.put(&slot.page.widget, x, flow.top(*number));
            } else {
                self.strip.move_(&slot.page.widget, x, flow.top(*number));
            }
        }
    }

    fn apply_jump(self: &Rc<Self>) {
        let Some(place) = self.jump.get() else { return };
        let reader = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(16), move || {
            let Some(reader) = reader.upgrade() else { return };
            if reader.jump.get() != Some(place) {
                return;
            }
            let flow = reader.flow.borrow();
            if !flow.loaded.contains_key(&place.page) && flow.pending.contains(&place.page) {
                return;
            }
            let y = flow.top(place.page) + f64::from(place.y) * flow.points_to_pixels(place.page);
            drop(flow);
            reader.scroll.vadjustment().set_value(y);
            reader.jump.set(None);
            reader.schedule_tiles();
        });
    }

    fn materialize(self: &Rc<Self>) {
        let Some(doc) = self.doc.get() else { return };
        let active = self.place.get().page;
        let mut flow = self.flow.borrow_mut();
        let estimated_visible = (self.scroll.height().max(300) as f64 / flow.height(active).max(1.0))
            .ceil()
            .clamp(1.0, 12.0) as u32;
        let end = (active + estimated_visible + 1).min(self.page_count.get());
        let start = active.saturating_sub(1).max(1);
        flow.wanted = (start, end);
        let dragging = self.selection.borrow().dragging();
        let removed: Vec<_> = flow
            .loaded
            .keys()
            .copied()
            .filter(|number| Some(*number) != dragging && !(flow.wanted.0..=flow.wanted.1).contains(number))
            .collect();
        for number in removed {
            if let Some(slot) = flow.loaded.remove(&number) {
                self.strip.remove(&slot.page.widget);
            }
        }
        // Start the current page first. The nearby pages use the same cancellable turn path.
        let order = std::iter::once(active).chain((start..=end).filter(|page| *page != active));
        let requests: Vec<_> = order
            .filter(|page| {
                !flow.loaded.contains_key(page) && !flow.pending.contains(page) && !flow.failed.contains(page)
            })
            .collect();
        let epoch = flow.epoch;
        for number in &requests {
            flow.pending.insert(*number);
        }
        drop(flow);
        for number in requests {
            let reader = self.clone();
            glib::spawn_future_local(async move {
                let current = || {
                    let flow = reader.flow.borrow();
                    reader.open.get() && flow.epoch == epoch && (flow.wanted.0..=flow.wanted.1).contains(&number)
                };
                let result = reader
                    .client
                    .request_preview_page(&PreviewPageRequest { doc, page: number }, current)
                    .await;
                if reader.flow.borrow().epoch != epoch {
                    return;
                }
                reader.flow.borrow_mut().pending.remove(&number);
                if !current() {
                    return;
                }
                let Ok(Reply::Page { value: meta }) = result else {
                    reader.fail_page(number, "preview-page-failed");
                    return;
                };
                reader.add_page(meta);
            });
        }
    }

    fn fail_page(self: &Rc<Self>, number: u32, message: &str) {
        self.flow.borrow_mut().failed.insert(number);
        if self.place.get().page == number {
            self.indicator.set_text("");
            self.report_page_error(number, message);
            self.apply_jump();
        }
    }

    fn add_page(self: &Rc<Self>, meta: PageMeta) {
        let width = self.flow.borrow().width;
        let points_to_pixels = f64::from(width) / f64::from(meta.width);
        let device = f64::from(self.scroll.scale_factor());
        let scale = (points_to_pixels * 1_000_000.0 * device).clamp(1.0, 16_000.0) as u32;
        let number = meta.page;
        let Some(page) = page_widget(&meta, width, scale).map(Rc::new) else {
            self.fail_page(number, "preview-error-image");
            return;
        };

        let label = short_label(&meta);
        if self.pages.string(number - 1).as_deref() != Some(label.as_str()) {
            self.pages.splice(number - 1, 1, &[&label]);
        }
        let weak = Rc::downgrade(self);
        let start = weak.clone();
        page.connect_selection(
            move || {
                let reader = start.upgrade()?;
                reader.scroll.grab_focus();
                Some(reader.begin_selection(number))
            },
            move |turn, range, presses, modifiers| {
                if let Some(reader) = weak.upgrade() {
                    reader.select(turn, range, presses, modifiers);
                }
            },
        );
        let slot = Rc::new(PageSlot {
            page,
            points_to_pixels,
            width_millipoints: meta.width,
            meta: RefCell::new(meta),
            text_loaded: Cell::new(false),
        });
        {
            let mut flow = self.flow.borrow_mut();
            flow.heights[(number - 1) as usize] = f64::from(slot.page.logical_height()) + PAGE_GAP;
            flow.loaded.insert(number, slot);
        }
        self.layout_strip();
        self.draw_marks();
        let place = self.place.get();
        if place.page == number {
            self.activate_place(place);
            self.materialize();
        } else if number < place.page && self.jump.get().is_none() {
            // Replacing an estimate above the viewport can change its absolute
            // offset. Preserve the same physical page and local y.
            self.jump.set(Some(place));
        }
        self.apply_jump();
        self.schedule_tiles();
    }

    fn load_text(self: &Rc<Self>, number: u32, slot: &Rc<PageSlot>) {
        let Some(doc) = self.doc.get() else { return };
        if slot.text_loaded.replace(true) {
            return;
        }
        let reader = self.clone();
        let slot = slot.clone();
        glib::spawn_future_local(async move {
            let current = || {
                reader.open.get()
                    && reader
                        .flow
                        .borrow()
                        .loaded
                        .get(&number)
                        .is_some_and(|page| Rc::ptr_eq(page, &slot))
            };
            let text = reader
                .client
                .request_preview_text(&PreviewPageRequest { doc, page: number }, current)
                .await;
            if current()
                && let Ok(Reply::Text { value: text }) = text
            {
                let weak = Rc::downgrade(&reader);
                let layout = weak.clone();
                let height = f64::from(slot.page.logical_height());
                slot.page.show_text(
                    text,
                    &word("preview-no-text"),
                    &word("preview-page-text"),
                    move |range| {
                        if let Some(reader) = weak.upgrade() {
                            let turn = reader.begin_selection(number);
                            reader.select(turn, range, 1, gdk::ModifierType::empty());
                        }
                    },
                    move |expanded| {
                        if let Some(reader) = layout.upgrade() {
                            reader.flow.borrow_mut().heights[(number - 1) as usize] =
                                height + PAGE_GAP + if expanded { 185.0 } else { 0.0 };
                            reader.layout_strip();
                        }
                    },
                );
            }
        });
    }

    fn schedule_tiles(self: &Rc<Self>) {
        let Some(doc) = self.doc.get() else { return };
        let generation = self.tile_generation.get() + 1;
        self.tile_generation.set(generation);
        let reader = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(std::time::Duration::from_millis(30)).await;
            let current = || reader.open.get() && reader.tile_generation.get() == generation;
            if !current() {
                return;
            }
            let x = reader.scroll.hadjustment();
            let y = reader.scroll.vadjustment();
            let top = y.value();
            let bottom = top + y.page_size().max(1.0);
            let mut visible: Vec<_> = {
                let flow = reader.flow.borrow();
                flow.loaded
                    .iter()
                    .filter_map(|(number, slot)| {
                        let page_top = flow.top(*number);
                        let page_bottom = page_top + f64::from(slot.page.logical_height());
                        if page_bottom <= top || page_top >= bottom {
                            slot.page.discard_tiles();
                            return None;
                        }
                        Some((
                            *number,
                            slot.page.clone(),
                            (top - page_top).max(0.0),
                            bottom.min(page_bottom) - top.max(page_top),
                        ))
                    })
                    .collect()
            };
            visible.sort_by_key(|(number, _, _, _)| *number);
            for (physical, page, y, height) in visible {
                let clips = page.visible_tiles(x.value(), y, x.page_size().max(1.0), height);
                let mut drawn = !clips.is_empty();
                for clip in clips {
                    let tile = reader
                        .client
                        .texture_bytes(doc, physical, page.scale(), Some(clip), false, current)
                        .await;
                    if !current() {
                        return;
                    }
                    if !tile.is_ok_and(|(clip, bytes)| page.show_tile(clip, bytes)) {
                        drawn = false;
                        if physical == reader.place.get().page {
                            reader.report_page_error(physical, "preview-page-failed");
                        }
                        break;
                    }
                }
                if drawn && reader.page_error.get() == Some(physical) {
                    reader.say("");
                }
            }
        });
    }

    fn resize(self: &Rc<Self>) {
        if self.doc.get().is_none() {
            return;
        }
        let resize = self.resize_revision.get() + 1;
        self.resize_revision.set(resize);
        let reader = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(140), move || {
            if let Some(reader) = reader.upgrade()
                && reader.open.get()
                && reader.resize_revision.get() == resize
            {
                reader.reset_flow(reader.place.get());
            }
        });
    }

    fn remember_scroll(self: &Rc<Self>, y: i32) {
        let Some(doc) = self.doc.get() else { return };
        let mut place = self.place.get();
        place.y = y;
        self.place.set(place);
        let scroll = self.scroll_revision.get() + 1;
        self.scroll_revision.set(scroll);
        let page = self.page_revision.get();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(220), move || {
            let Some(reader) = weak.upgrade() else { return };
            glib::spawn_future_local(async move {
                let _: std::io::Result<Reply> = reader
                    .client
                    .request_preview_place(
                        &PreviewPlaceRequest {
                            doc,
                            page: place.page,
                            y: Some(reader.place.get().y),
                        },
                        || {
                            reader.open.get()
                                && reader.scroll_revision.get() == scroll
                                && reader.page_revision.get() == page
                        },
                    )
                    .await;
            });
        });
    }

    fn step_page(self: &Rc<Self>, direction: i32) {
        self.navigate(
            PreviewPlace {
                page: self.place.get().page.saturating_add_signed(direction),
                y: 0,
            },
            false,
        );
    }

    fn zoom(self: &Rc<Self>, factor: f64) {
        let flow = self.flow.borrow();
        let Some(slot) = flow.loaded.get(&self.place.get().page) else {
            return;
        };
        let width = ibis_engine::preview::zoom_width(flow.width, slot.width_millipoints, factor);
        if width == flow.width {
            return;
        }
        drop(flow);
        self.manual_width.set(Some(width));
        self.reset_flow(self.place.get());
    }

    fn history(self: &Rc<Self>, back: bool) {
        let place = {
            let (earlier, later) = &mut *self.history.borrow_mut();
            let (from, to) = if back { (earlier, later) } else { (later, earlier) };
            from.pop().inspect(|_| to.push(self.place.get()))
        };
        if let Some(place) = place {
            self.navigate(place, false);
        }
    }

    // Each visible page can carry both Find results and a selection.
    fn draw_marks(&self) {
        let hits = self.hits.borrow();
        let selection = self.selection.borrow();
        for (&page, slot) in &self.flow.borrow().loaded {
            let (matches, mut active) = page_marks(page, &hits, self.current_hit.get(), selection.value());
            if let Some(hit) = self.anchor_hit.borrow().as_ref().filter(|hit| hit.place.page == page) {
                active.extend_from_slice(&hit.rects);
            }
            slot.page.show_marks(matches, active);
            let saved = self.saved.borrow();
            let here = saved.iter().flat_map(|mark| {
                // Zotero's first color, for a highlight that names none.
                let color = mark.color.as_deref().unwrap_or("#ffd400");
                let color = gdk::RGBA::parse(color).unwrap_or(gdk::RGBA::BLACK);
                let places = mark.places.iter().filter(|place| place.page == page);
                places.map(move |place| (color, place.rects.clone()))
            });
            slot.page.show_highlights(here.collect());
        }
    }

    fn show_find(&self) {
        if self.doc.get().is_none() {
            if let Some(state) = self.scroll.child().and_downcast::<adw::StatusPage>() {
                if !state
                    .child()
                    .is_some_and(|actions| actions.child_focus(gtk::DirectionType::TabForward))
                {
                    self.say(&state.title());
                }
            } else {
                self.say(&word("preview-loading"));
            }
            return;
        }
        self.find_bar.set_visible(true);
        self.find.grab_focus();
    }

    fn close_find(self: &Rc<Self>) {
        self.find_bar.set_visible(false);
        self.find.set_text("");
        self.find_matches(String::new(), false);
        self.scroll.grab_focus();
    }

    /// `recognize` reads scanned pages on the way, which takes seconds for each.
    fn find_matches(self: &Rc<Self>, query: String, recognize: bool) {
        let Some(doc) = self.doc.get() else { return };
        let move_to_first =
            (self.anchored_query.take().as_deref() != Some(query.as_str())).then(|| self.follow_generation.get());
        let generation = self.find_revision.get() + 1;
        self.find_revision.set(generation);
        self.hits.borrow_mut().clear();
        self.incomplete.take();
        self.current_hit.set(None);
        self.draw_marks();
        self.find_count.set_text("");
        // The keyboard must not be left on a button that is gone.
        if self.find_scans.has_focus() {
            self.find.grab_focus();
        }
        self.find_scans.set_visible(false);
        self.match_page.set_visible(!query.trim().is_empty());
        self.searching.set_spinning(!query.trim().is_empty());
        while let Some(child) = self.matches.first_child() {
            self.matches.remove(&child);
        }
        if query.trim().is_empty() {
            return;
        }
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || reader.open.get() && reader.find_revision.get() == generation;
            let mut from = 0;
            while current() {
                let found = reader
                    .client
                    .request_preview_find(
                        &PreviewFindRequest {
                            doc,
                            query: query.clone(),
                            from: Some(from),
                            recognize,
                        },
                        current,
                    )
                    .await;
                let Ok(Reply::Hits { value: found }) = found else {
                    if current() {
                        reader.searching.stop();
                        let problem = if reader.hits.borrow().is_empty() {
                            "picker-native-request-failed"
                        } else {
                            "preview-find-incomplete"
                        };
                        reader.incomplete.replace(Some(word(problem)));
                        reader.match_count();
                    }
                    return;
                };
                let done = found.done || found.searched_pages <= from;
                if !current() {
                    return;
                }
                if let Some(notice) = found.notice.or(found.incomplete) {
                    reader.incomplete.replace(Some(notice));
                }
                if let Some(scans) = &found.scans {
                    reader.find_scans.set_label(scans);
                    reader.find_scans.set_visible(true);
                }
                for hit in found.hits {
                    let index = reader.hits.borrow().len();
                    let button = gtk::Button::with_label(&hit.snippet);
                    button.add_css_class("flat");
                    if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                        label.set_wrap(true);
                        label.set_xalign(0.0);
                    }
                    reader.hits.borrow_mut().push(hit);
                    reader.connect(button.clone(), move |reader| reader.jump_match(index));
                    reader.matches.append(&button);
                    if found.review && index == 0 {
                        reader.stack.set_visible_child_name("matches");
                        reader.split.set_show_sidebar(true);
                    } else if !found.review && index == 1 {
                        reader.stack.set_visible_child_name("matches");
                    }
                }
                if !found.review
                    && move_to_first == Some(reader.follow_generation.get())
                    && reader.current_hit.get().is_none()
                    && !reader.hits.borrow().is_empty()
                {
                    reader.jump_match(0);
                } else {
                    reader.draw_marks();
                }
                if done {
                    reader.searching.stop();
                }
                // None yet is not none: the rest of the paper is still searched.
                if done || !reader.hits.borrow().is_empty() {
                    reader.match_count();
                }
                if let Some(reading) = found.reading.filter(|_| !done) {
                    reader.find_count.set_text(&reading);
                    reader
                        .find_count
                        .announce(&reading, gtk::AccessibleAnnouncementPriority::Low);
                }
                if done {
                    break;
                }
                from = found.searched_pages;
            }
        });
    }

    fn jump_match(self: &Rc<Self>, index: usize) {
        let Some(place) = self.hits.borrow().get(index).map(|hit| hit.place) else {
            return;
        };
        self.current_hit.set(Some(index));
        self.draw_marks();
        self.match_count();
        self.navigate(place, true);
    }

    fn step_match(self: &Rc<Self>, step: i32) {
        let count = self.hits.borrow().len();
        if count != 0 {
            let index = self
                .current_hit
                .get()
                .map_or(0, |current| (current as i32 + step).rem_euclid(count as i32) as usize);
            self.jump_match(index);
        }
    }

    fn match_count(&self) {
        let count = self.hits.borrow().len().to_string();
        let index = self.current_hit.get().map(|index| index + 1).unwrap_or(0).to_string();
        let mut message = if count == "0" {
            self.incomplete
                .borrow()
                .clone()
                .unwrap_or_else(|| word("preview-no-matches"))
        } else {
            word_with("preview-match-count", &[("index", &index), ("count", &count)])
        };
        if count != "0"
            && let Some(incomplete) = self.incomplete.borrow().as_ref()
        {
            message.push_str(" · ");
            message.push_str(incomplete);
        }
        self.find_count.set_text(&message);
        if !self.searching.is_spinning() {
            self.find_count
                .announce(&message, gtk::AccessibleAnnouncementPriority::Low);
        }
    }

    fn stop(&self) {
        self.open.set(false);
        self.cancel_reading();
        self.selection.borrow_mut().reset();
        self.close_review();
    }

    fn close_review(&self) {
        if let Some(dialog) = self.review.upgrade() {
            dialog.force_close();
        }
    }

    fn begin_selection(self: &Rc<Self>, number: u32) -> u64 {
        let turn = self.selection.borrow_mut().begin(number);
        self.close_review();
        self.say("");
        if self.place.get().page != number {
            self.activate_place(PreviewPlace { page: number, y: 0 });
        }
        self.show_selection();
        turn
    }

    fn show_selection(self: &Rc<Self>) {
        self.fill_pages();
        let selection = self.selection.borrow();
        self.change_selection
            .set_visible(selection.pending() || selection.value().is_some());
        self.draw_marks();
    }

    fn clear_selection(self: &Rc<Self>) {
        self.close_review();
        let turn = self.selection.borrow_mut().begin(self.place.get().page);
        self.select(turn, SelectionInput::Clear, 1, gdk::ModifierType::empty());
    }

    fn select(self: &Rc<Self>, turn: u64, input: SelectionInput, presses: i32, modifiers: gdk::ModifierType) {
        let Some(doc) = self.doc.get() else { return };
        if !self.selection.borrow().current(turn) {
            return;
        }
        let mode = match presses {
            _ if modifiers.contains(gdk::ModifierType::ALT_MASK) => PreviewSelectionMode::Region,
            2 => PreviewSelectionMode::Word,
            3.. => PreviewSelectionMode::Line,
            _ => PreviewSelectionMode::Text,
        };
        let extend = matches!(mode, PreviewSelectionMode::Text) && modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let request = self.selection.borrow_mut().release(doc, input, mode, extend);
        self.show_selection();
        let request = match request {
            Ok(request) => request,
            Err(reason) => return self.say(&reason),
        };
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || reader.open.get() && reader.selection.borrow().current(turn);
            let result = match request {
                Some(request) => reader.client.request_preview_select(&request, current).await,
                None => {
                    reader
                        .client
                        .request_preview_act(&PreviewActRequest::new(doc, Action::ClearSelection), current)
                        .await
                }
            };
            if !current() {
                return;
            }
            let outcome = reader.selection.borrow_mut().finish(turn, result);
            reader.show_selection();
            if reader.selection.borrow().value().is_some_and(|s| !s.text.is_empty()) {
                reader
                    .scroll
                    .announce(&word("reader-selection"), gtk::AccessibleAnnouncementPriority::Low);
            }
            reader.dispatch(outcome);
        });
    }

    fn act(self: &Rc<Self>, action: Action) {
        self.press(action, Origin::Bar);
    }

    fn press(self: &Rc<Self>, action: Action, origin: Origin) {
        let Some(doc) = self.doc.get() else { return };
        let params = PreviewActRequest {
            page: Some(self.place.get().page),
            pages: Some(self.page_field()),
            ..PreviewActRequest::new(doc, action)
        };
        let outcome = self.selection.borrow_mut().press(params, origin);
        self.dispatch(outcome);
    }

    fn dispatch(self: &Rc<Self>, outcome: Outcome) {
        match outcome {
            Outcome::Wait => (),
            Outcome::Say(message) => self.say(&message),
            Outcome::Run(intent) => self.send_action(intent.at_page(self.place.get().page)),
        }
    }

    fn cancel_reading(&self) {
        self.reading.send_modify(|turn| *turn += 1);
    }

    fn send_action(self: &Rc<Self>, Intent { mut params, save }: Intent) {
        let doc = params.doc;
        let action = params.action;
        if matches!(action, Action::UseOriginal | Action::CompareTranslation) {
            let reader = self.clone();
            glib::spawn_future_local(async move {
                if let Err(message) = reader.two_languages(action, params.selection).await {
                    reader.say(&message);
                }
            });
            return;
        }
        let submitting = action.cites() || action == Action::Resume;
        let context = self.page_context();
        if submitting && self.pages_field.submitting.get() == Some(context) {
            return;
        }
        if action.cites() && !self.can_cite.get() {
            return;
        }
        if action == Action::Cite && !self.link.get_visible() {
            if params.page != Some(self.place.get().page) {
                return;
            }
            let Some(revision) = self.citation_revision() else {
                return;
            };
            params.revision = Some(revision);
            params.pages = Some(self.page_field());
        }
        self.pages_field.submit.set(false);
        self.dismiss_pages();
        let passage = (params.action.quotes()
            || matches!(
                params.action,
                Action::Share | Action::Copy | Action::Cite | Action::Add | Action::CiteSelection | Action::Resume
            ))
        .then(|| self.selection.borrow().turn);
        let proposing =
            (matches!(params.action, Action::LinkReference) || params.action.cites()) && self.link.get_visible();
        if proposing && self.linking.replace(true) {
            return self.say(&word("picker-native-request-failed"));
        }
        if submitting {
            self.pages_field.submitting.set(Some(context));
        }
        let shared = (params.action == Action::Share && params.selection.is_some())
            .then(|| self.selection.borrow().value().map(|selection| selection.text.clone()))
            .flatten();
        let reading = matches!(params.action, Action::ReadPage);
        if reading {
            self.cancel_reading();
            self.say(&word("preview-reading"));
        }
        let turn = *self.reading.borrow();
        let changes = reading.then(|| self.reading.subscribe());
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || {
                reader.open.get()
                    && reader.doc.get() == Some(doc)
                    && (!reading || *reader.reading.borrow() == turn)
                    && (!submitting || context == reader.page_context())
                    && passage.is_none_or(|id| reader.selection.borrow().current(id))
            };
            let result = if let Some(mut changes) = changes {
                reader
                    .client
                    .request_until::<ibis_engine::shell_methods::PreviewAct>(&params, current, changes.changed())
                    .await
            } else {
                reader
                    .client
                    .reader_action(&params, current, &|next| {
                        // The picker delivers this citation, so nothing is left to do here.
                        if next == PreviewNext::Deliver
                            && let Some(window) = reader.window.upgrade()
                        {
                            window.close();
                        }
                        (reader.picker_updated)(next);
                    })
                    .await
            };
            if submitting && reader.pages_field.submitting.get() == Some(context) {
                reader.pages_field.submitting.set(None);
            }
            if proposing {
                reader.linking.set(false);
            }
            let Some(window) = reader.window.upgrade().filter(|_| current()) else {
                return;
            };
            if reading && reader.status.text().as_str() == word("preview-reading") {
                reader.say("");
            }
            let (effect, for_passage) = match result {
                Ok(Reply::Citation { .. }) => return reader.refresh_citation(),
                Ok(linked @ Reply::Linked { doc: id, .. }) if id == doc => return reader.apply_link(linked),
                Ok(Reply::Link { value }) if value.doc == doc => {
                    reader.linking.set(true);
                    let resume = link::present(reader.clone(), &window, *value).await;
                    reader.linking.set(false);
                    if resume && current() {
                        reader.send_action(Intent {
                            params: PreviewActRequest::new(doc, Action::Resume),
                            save: false,
                        });
                    }
                    return;
                }
                _ if matches!(action, Action::RestoreLink) => return,
                Ok(Reply::Effect {
                    value,
                    relabeled,
                    selected,
                }) => {
                    let passage = selected.is_some();
                    reader.relabel(relabeled, selected);
                    (value, passage)
                }
                Err(error)
                    if error
                        .get_ref()
                        .is_some_and(|cause| cause.is::<crate::engine::Refusal>()) =>
                {
                    return reader.say(&error.to_string());
                }
                Ok(Reply::Failure { message, .. }) => return reader.say(&message),
                _ => return reader.say(&word("picker-native-request-failed")),
            };
            match effect {
                Effect::Print { lease, .. } => {
                    let _ = reader
                        .client
                        .request_preview_release(&PreviewReleaseRequest { doc, lease }, || true)
                        .await;
                    reader.say(&word("preview-error-print"));
                }
                Effect::PageText { scanned, text } => reader.show_page_text(&window, &text, scanned),
                Effect::Copy {
                    text,
                    html,
                    rtf,
                    notice,
                } => {
                    copy(&window.clipboard(), &text, html, rtf);
                    if let Some(notice) = notice {
                        reader.say(&notice);
                    } else {
                        reader.confirm_copy();
                    }
                }
                Effect::Added { notice, .. } => {
                    reader.refresh_citation();
                    reader.say(&notice.unwrap_or_else(|| word("palette-added")));
                }
                Effect::Uri { uri } => {
                    gtk::UriLauncher::new(&uri).launch(Some(&window), gio::Cancellable::NONE, |_| {})
                }
                Effect::File { path, name } if save => reader.save_as(&window, &path, &name),
                Effect::File { path, name } => match shared {
                    Some(passage) => reader.share(&window, &path, &name, &passage),
                    None => reader.open_with(&window, &path),
                },
                Effect::Page { problem } => reader.ask_pages(&problem, true, for_passage),
                Effect::None {} if matches!(action, Action::Zotero) => {
                    reader.zotero.set_visible(false);
                    reader.say(&word("preview-error-unavailable"));
                }
                Effect::None {} => (),
            }
        });
    }

    /// The page's words, to read and copy.
    fn show_page_text(&self, window: &adw::ApplicationWindow, text: &str, scanned: bool) {
        let title = word(if scanned {
            "preview-review-scan"
        } else {
            "preview-page-text"
        });
        let field = gtk::TextView::builder()
            .editable(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .top_margin(design::GAP_GROUP)
            .bottom_margin(design::GAP_GROUP)
            .left_margin(design::GAP_SECTION)
            .right_margin(design::GAP_SECTION)
            .build();
        field.update_property(&[gtk::accessible::Property::Label(&title)]);
        field.buffer().set_text(text);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&adw::HeaderBar::new());
        view.set_content(Some(&scroller(&field)));
        let dialog = adw::Dialog::builder()
            .title(&title)
            .content_width(560)
            .content_height(480)
            .child(&view)
            .build();
        AdwDialogExt::set_focus(&dialog, Some(&field));
        dialog.present(Some(window));
    }

    /// Shows the page numbers an answer changed, in the page, footer and sidebar.
    fn relabel(self: &Rc<Self>, pages: Vec<PageMeta>, selected: Option<String>) {
        if let Some(pages) = selected {
            self.selection.borrow_mut().relabel(pages);
        }
        for value in pages {
            if let Some(slot) = self.flow.borrow().loaded.get(&value.page) {
                slot.meta.replace(value.clone());
                slot.page.widget.update_property(&[
                    gtk::accessible::Property::Label(&value.indicator),
                    gtk::accessible::Property::Description(&value.description),
                ]);
            }
            if value.page > 0 && value.page <= self.pages.n_items() {
                self.pages.splice(value.page - 1, 1, &[&short_label(&value)]);
            }
            if self.place.get().page == value.page {
                self.indicator.set_tooltip_text(Some(&value.description));
            }
        }
        self.fill_pages();
    }

    fn print(self: &Rc<Self>) {
        let (Some(doc), Some(window)) = (self.doc.get(), self.window.upgrade()) else {
            return;
        };
        self.print.set_sensitive(false);
        let reader = self.clone();
        glib::spawn_future_local(async move {
            if let Err(error) = reader.print_document(doc, &window).await
                && reader.open.get()
                && !error.matches(gtk::DialogError::Dismissed)
                && !error.matches(gtk::DialogError::Cancelled)
                && !error.matches(gio::IOErrorEnum::Cancelled)
            {
                reader.say(&word("picker-native-request-failed"));
            }
            if reader.open.get() {
                reader.print.set_sensitive(true);
            }
        });
    }

    async fn print_document(&self, doc: u64, window: &adw::ApplicationWindow) -> Result<(), glib::Error> {
        let dialog = gtk::PrintDialog::builder()
            .modal(true)
            .title(word("preview-print"))
            .build();
        let setup = dialog.setup_future(Some(window)).await?;
        let cancelled = || glib::Error::new(gtk::DialogError::Cancelled, "");
        let failed = || glib::Error::new(gtk::DialogError::Failed, "");
        if !self.open.get() {
            return Err(cancelled());
        }
        let settings = setup.print_settings();
        let count = self.page_count.get() as i32;
        let pages: Option<Vec<u32>> = match settings.print_pages() {
            gtk::PrintPages::All => None,
            gtk::PrintPages::Current => Some(vec![self.place.get().page]),
            gtk::PrintPages::Ranges => {
                let mut included = vec![false; count as usize];
                for range in settings.page_ranges() {
                    let end = if range.end() < 0 {
                        count - 1
                    } else {
                        range.end().min(count - 1)
                    };
                    for index in range.start().max(0)..=end {
                        included[index as usize] = true;
                    }
                }
                Some(
                    included
                        .into_iter()
                        .enumerate()
                        .filter_map(|(index, print)| print.then_some(index as u32 + 1))
                        .collect(),
                )
            }
            _ => return Err(failed()),
        };
        // A print backend receives the already-selected physical pages. Reset the
        // range so a backend that also supports ranges does not apply it twice.
        settings.set_print_pages(gtk::PrintPages::All);
        settings.unset("page-ranges");
        let effect = self
            .client
            .act(
                PreviewActRequest {
                    print_pages: pages,
                    ..PreviewActRequest::new(doc, Action::Print)
                },
                || self.open.get(),
            )
            .await
            .map_err(|_| failed())?;
        let Effect::Print { path, lease } = effect else {
            return Err(failed());
        };
        let result = if self.open.get() {
            dialog
                .print_file_future(Some(window), Some(&setup), &gio::File::for_path(path))
                .await
        } else {
            Err(cancelled())
        };
        let _ = self
            .client
            .request_preview_release(&PreviewReleaseRequest { doc, lease }, || true)
            .await;
        result
    }

    /// The system's own list of apps for a file.
    fn open_with(self: &Rc<Self>, window: &adw::ApplicationWindow, path: &str) {
        let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
        launcher.set_always_ask(true);
        let weak = Rc::downgrade(self);
        launcher.launch(Some(window), gio::Cancellable::NONE, move |result| {
            if result.is_err_and(|problem| !crate::dismissed(&problem))
                && let Some(reader) = weak.upgrade()
            {
                reader.say(&word("picker-native-request-failed"));
            }
        });
    }

    fn save_as(self: &Rc<Self>, window: &adw::ApplicationWindow, path: &str, name: &str) {
        let file = gio::File::for_path(path);
        let dialog = gtk::FileDialog::builder().initial_name(name).modal(true).build();
        let weak = Rc::downgrade(self);
        let turn = self.selection.borrow().turn;
        dialog.save(Some(window), gio::Cancellable::NONE, move |destination| {
            let Ok(destination) = destination else { return };
            if !weak.upgrade().is_some_and(|reader| reader.review_current(turn)) {
                return;
            }
            file.copy_async(
                &destination,
                gio::FileCopyFlags::OVERWRITE,
                glib::Priority::DEFAULT,
                gio::Cancellable::NONE,
                None,
                move |result| {
                    if result.is_err()
                        && let Some(reader) = weak.upgrade()
                    {
                        reader.say(&word("picker-native-request-failed"));
                    }
                },
            );
        });
    }

    fn review_current(&self, turn: u64) -> bool {
        self.open.get() && self.client.current() && self.selection.borrow().current(turn)
    }

    /// A passage or part of a page is seen before it goes anywhere.
    fn share(self: &Rc<Self>, window: &adw::ApplicationWindow, path: &str, name: &str, passage: &str) {
        let file = gio::File::for_path(path);
        let share = adw::Dialog::builder()
            .title(word("preview-share"))
            .content_width(380)
            .build();
        let body = adw::ToolbarView::new();
        body.add_top_bar(&adw::HeaderBar::new());
        let view = column();
        view.set_margin_start(design::GAP_SECTION);
        view.set_margin_end(design::GAP_SECTION);
        view.set_margin_bottom(design::GAP_SECTION);
        let label = gtk::Label::builder().label(name).wrap(true).build();
        view.append(&label);
        if name.ends_with(".bmp") {
            let picture = gtk::Picture::for_file(&file);
            picture.set_height_request(200);
            view.append(&picture);
        } else {
            let preview = gtk::Label::builder().label(passage).wrap(true).selectable(true).build();
            let scroll = scroller(&preview);
            scroll.set_min_content_height(160);
            view.append(&scroll);
        }
        let turn = self.selection.borrow().turn;
        let weak = Rc::downgrade(self);
        let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        drag.connect_prepare(move |_, _, _| {
            weak.upgrade().filter(|reader| reader.review_current(turn))?;
            let files = gdk::FileList::from_array(std::slice::from_ref(&file));
            Some(gdk::ContentProvider::for_value(&files.to_value()))
        });
        label.add_controller(drag);
        let buttons = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .homogeneous(true)
            .build();
        let open = gtk::Button::with_label(&word("home-open-with"));
        open.add_css_class("suggested-action");
        let save = gtk::Button::with_label(&word("preview-save-as"));
        let (path, name) = (path.to_owned(), name.to_owned());
        for (button, saves) in [(save, true), (open, false)] {
            let (weak, parent) = (Rc::downgrade(self), window.downgrade());
            let (path, name) = (path.clone(), name.clone());
            button.connect_clicked(move |_| {
                if let (Some(reader), Some(window)) = (weak.upgrade(), parent.upgrade()) {
                    if !reader.review_current(turn) {
                        return reader.say(&word("picker-native-request-failed"));
                    }
                    if saves {
                        reader.save_as(&window, &path, &name);
                    } else {
                        reader.open_with(&window, &path);
                    }
                }
            });
            buttons.append(&button);
        }
        view.append(&buttons);
        body.set_content(Some(&view));
        share.set_child(Some(&body));
        self.close_review();
        self.review.set(Some(&share));
        share.present(Some(window));
    }

    fn report_page_error(&self, page: u32, key: &str) {
        if self.page_error.get() != Some(page) {
            self.say(&word(key));
            self.page_error.set(Some(page));
            self.retry_page.set_visible(true);
        }
    }

    fn say(&self, text: &str) {
        self.page_error.set(None);
        self.retry_page.set_visible(false);
        self.status.set_text(text);
        self.status.set_visible(!text.is_empty());
        if !text.is_empty() {
            self.status.announce(text, gtk::AccessibleAnnouncementPriority::Low);
        }
    }
}

fn copy(clipboard: &gdk::Clipboard, text: &str, html: Option<String>, rtf: Option<String>) {
    let mut providers = vec![gdk::ContentProvider::for_value(&text.to_value())];
    for (content, mime) in [(html, "text/html"), (rtf, "text/rtf")] {
        if let Some(content) = content {
            providers.push(gdk::ContentProvider::for_bytes(
                mime,
                &glib::Bytes::from_owned(content.into_bytes()),
            ));
        }
    }
    let _ = clipboard.set_content(Some(&gdk::ContentProvider::new_union(&providers)));
}

fn page_list(model: &gtk::StringList) -> (gtk::ListView, gtk::SignalListItemFactory, gtk::SingleSelection) {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        if let Some(item) = object.downcast_ref::<gtk::ListItem>() {
            let cell = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_TIGHT)
                .margin_top(design::GAP_RELATED)
                .margin_bottom(design::GAP_RELATED)
                .margin_start(design::GAP_GROUP)
                .margin_end(design::GAP_GROUP)
                .build();
            let image = gtk::Picture::builder()
                .accessible_role(gtk::AccessibleRole::Presentation)
                .can_shrink(true)
                .content_fit(gtk::ContentFit::Contain)
                .height_request(108)
                .width_request(108)
                .halign(gtk::Align::Center)
                .build();
            let label = gtk::Label::builder().xalign(0.5).wrap(true).build();
            cell.append(&image);
            cell.append(&label);
            item.set_child(Some(&cell));
        }
    });
    let selection = gtk::SingleSelection::new(Some(model.clone()));
    let list = gtk::ListView::new(Some(selection.clone()), Some(factory.clone()));
    list.set_single_click_activate(true);
    list.add_css_class("navigation-sidebar");
    (list, factory, selection)
}

fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED)
}

fn scroller(content: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(content)
        .build()
}

fn button(icon: &str, label: &str) -> gtk::Button {
    let label = word(label);
    let button = gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(&label)
        .css_classes(["flat"])
        .focus_on_click(false)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&label)]);
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::preview::PreviewSelectionPage as SelectionPage;

    #[test]
    fn manual_zoom_keeps_its_width_until_reset() {
        assert_eq!(page_width(580, None), 548);
        assert_eq!(page_width(832, None), 800);
        assert_eq!(page_width(1500, None), 850);
        assert_eq!(page_width(1036, Some(1200)), 1200);
        assert_eq!(page_width(836, Some(1200)), 1200);
    }

    #[test]
    fn find_marks_follow_the_query_without_erasing_a_selection_on_another_page() {
        let rect = |top| PreviewRect {
            left: 1,
            top,
            right: 8,
            bottom: top + 1,
        };
        let hit = |page, y| Hit {
            place: PreviewPlace { page, y },
            rects: vec![rect(y)],
            snippet: String::new(),
            sentence: None,
        };
        let hits = [hit(1, 4), hit(2, 7), hit(2, 12)];
        let selection = Selection {
            id: 1,
            text: String::new(),
            pages: String::new(),
            rects_by_page: vec![SelectionPage {
                page: 1,
                rects: vec![rect(2)],
            }],
        };
        let marks = |page, hits: &[Hit]| page_marks(page, hits, Some(1), Some(&selection));
        assert_eq!(marks(2, &hits), (vec![rect(12)], vec![rect(7)]));
        assert_eq!(marks(1, &hits), (vec![rect(4)], vec![rect(2)]));
        assert_eq!(marks(1, &[]), (vec![], vec![rect(2)]));
        assert_eq!(marks(2, &[]), (vec![], vec![]));
    }
}
