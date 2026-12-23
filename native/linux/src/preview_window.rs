//! GNOME's native PDF Preview window.
use crate::{
    design,
    preview_client::Client,
    preview_page::{Page, PageRange},
    word, word_with,
};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_core::contract::preview::{
    PreviewAnchor, PreviewCommand as Command, PreviewCommandNeeds as Needs, PreviewEffect as Effect, PreviewHit as Hit,
    PreviewPageReply as PageMeta, PreviewPlace, PreviewRect, PreviewReply as Reply, PreviewSelection as Selection,
    PreviewShortcut as Shortcut,
};
use ibis_engine::preview::PageInfo;
use ibis_engine::preview::contract::{
    PreviewActRequest, PreviewAction as Action, PreviewCatalogueRequest, PreviewDocRequest, PreviewFindMode,
    PreviewFindRequest, PreviewOpenRequest, PreviewPageRequest, PreviewPlaceRequest, PreviewPoint,
    PreviewReleaseRequest, PreviewReview, PreviewSelectRequest, PreviewSelectionMode, PreviewTargetRequest,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod link;

fn action_selection(action: Action, selection: Option<&Selection>) -> Option<u64> {
    match action {
        Action::Share | Action::Copy | Action::CopyWithCitation | Action::CiteSelection => selection.map(|s| s.id),
        Action::RestoreLink
        | Action::LinkReference
        | Action::Cite
        | Action::CiteThrough
        | Action::AnswerPage
        | Action::Resume
        | Action::Open
        | Action::Zotero
        | Action::ReadPage
        | Action::Print
        | Action::Highlight
        | Action::Passages
        | Action::ExportPassages => None,
    }
}

/// Whether a menu command can run with this selection.
fn allows(command: &Command, selection: Option<&Selection>, citable: bool) -> bool {
    (citable || !command.cites)
        && match command.needs {
            Needs::Page | Needs::Zotero => true,
            Needs::Selection => selection.is_some(),
            Needs::Text => selection.is_some_and(|selection| !selection.text.is_empty()),
        }
}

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
    manual.unwrap_or_else(|| (viewport - 36).max(300))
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
    indicator: RefCell<String>,
    description: RefCell<String>,
    text_loaded: Cell<bool>,
}

#[derive(Default)]
struct ReaderSelection {
    value: RefCell<Option<Selection>>,
    generation: Cell<u64>,
    anchor: Cell<Option<PreviewPoint>>,
}

impl ReaderSelection {
    fn begin(
        &self,
        page: u32,
        range: Option<PageRange>,
        clicked: bool,
        extend: bool,
    ) -> Option<(PreviewPoint, PreviewPoint)> {
        self.generation.set(self.generation.get() + 1);
        self.value.take();
        let previous = self.anchor.take();
        let (from, to) = range.filter(|(from, to)| clicked || from != to)?;
        let start = PreviewPoint {
            page,
            x: from.0,
            y: from.1,
        };
        let anchor = if extend { previous.unwrap_or(start) } else { start };
        self.anchor.set(Some(anchor));
        Some((anchor, PreviewPoint { page, x: to.0, y: to.1 }))
    }
}

struct Reader {
    client: Client,
    window: glib::WeakRef<adw::ApplicationWindow>,
    close_handler: Cell<Option<glib::SignalHandlerId>>,
    handle_key: RefCell<Option<ibis_core::contract::Fingerprint>>,
    title: adw::WindowTitle,
    split: adw::OverlaySplitView,
    scroll: gtk::ScrolledWindow,
    strip: gtk::Fixed,
    flow: RefCell<Flow>,
    jump: Cell<Option<PreviewPlace>>,
    contents: gtk::Box,
    pages: gtk::StringList,
    page_selection: gtk::SingleSelection,
    thumbnails: tokio::sync::Semaphore,
    indicator: gtk::Label,
    status: gtk::Label,
    retry_page: gtk::Button,
    page_error: Cell<Option<u32>>,
    cite: gtk::Button,
    link: gtk::Button,
    linking: Cell<bool>,
    print: gtk::Button,
    handoff: gtk::Button,
    zotero: gtk::Button,
    back: gtk::Button,
    forward: gtk::Button,
    change_selection: gtk::Box,
    find_button: gtk::Button,
    find_bar: gtk::Box,
    find: gtk::SearchEntry,
    find_count: gtk::Label,
    matches: gtk::Box,
    current_hit: Cell<Option<usize>>,
    anchor_hit: RefCell<Option<Hit>>,
    anchored_query: RefCell<Option<String>>,
    hits: RefCell<Vec<Hit>>,
    saved: RefCell<Vec<ibis_core::contract::preview::PreviewSelectionPage>>,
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
    selection: ReaderSelection,
    history: RefCell<(Vec<PreviewPlace>, Vec<PreviewPlace>)>,
    picker_updated: Box<dyn Fn()>,
    identity: RefCell<Option<ibis_core::contract::Fingerprint>>,
    follow_generation: Cell<u64>,
    page_prompt: RefCell<Option<gtk::Box>>,
    page_dialog: glib::WeakRef<adw::AlertDialog>,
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

pub fn peek(
    slot: &gtk::Box,
    client: Client,
    target: PreviewTargetRequest,
    library: Option<String>,
    revision: u64,
    expand: Rc<dyn Fn(Location)>,
    updated: Rc<dyn Fn()>,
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
        };
        let result = client.request_preview_open(&request, current).await;
        let Some(view) = slot.upgrade().filter(|_| current()) else {
            return;
        };
        let opened = match result {
            Ok(Reply::Open { value }) => value,
            other => {
                let (message, uri, retry) = match other {
                    Ok(Reply::Failure {
                        error,
                        recovery_uri,
                        retry,
                        ..
                    }) => (error, recovery_uri, retry),
                    _ => ("picker-native-request-failed".to_owned(), None, false),
                };
                view.append(&gtk::Label::new(Some(&word(&message))));
                if retry {
                    let button = gtk::Button::with_label(&word("preview-retry"));
                    let retry_slot = slot.clone();
                    button.connect_clicked(move |_| {
                        if let Some(view) = retry_slot.upgrade() {
                            while let Some(child) = view.first_child() {
                                view.remove(&child);
                            }
                            peek(
                                &view,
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
                if let Some(uri) = uri {
                    view.append(&peek_recovery(slot.clone(), uri));
                }
                return;
            }
        };
        let page = opened.anchor.place.page;
        let anchor = opened.anchor;
        if let Some(quote) = &anchor.quote {
            let label = gtk::Label::new(Some(quote));
            label.set_wrap(true);
            view.append(&label);
        }
        let marks = anchor.hit.as_ref().map(|hit| hit.rects.clone()).unwrap_or_default();
        let expand = Rc::new(move |cite| {
            expand(Location::from_peek(revision, anchor.clone(), cite));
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
        if let Some(meta) = meta {
            let longest = meta.width.max(meta.height).max(1) as u32;
            let scale = (320_000_000 / longest).clamp(1, 16_000);
            let width = (160 * i64::from(meta.width) / i64::from(longest)).max(1) as i32;
            if let Some(preview) = page_widget(&meta, width, scale)
                && let Ok((clip, bytes)) = lease
                    .client
                    .texture_bytes(lease.doc, page, scale, None, false, current)
                    .await
                && preview.show_tile(clip, bytes)
                && let Some(view) = slot.upgrade().filter(|_| current())
            {
                preview.show_marks(Vec::new(), marks);
                view.append(&preview.widget);
            }
        }
        let Some(view) = slot.upgrade().filter(|_| current()) else {
            return;
        };
        let controls = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        for (label, action) in [
            ("preview-cite-page", Action::Cite),
            ("preview-open-in", Action::Open),
            ("preview-open-zotero", Action::Zotero),
        ] {
            if matches!(action, Action::Zotero) && !opened.zotero {
                continue;
            }
            let button = gtk::Button::with_label(&word(label));
            if matches!(action, Action::Cite) {
                button.set_sensitive(opened.reference.is_some());
            }
            let (lease, slot, expand, updated) = (lease.clone(), slot.clone(), expand.clone(), updated.clone());
            button.connect_clicked(move |button| {
                let button = button.downgrade();
                let (lease, slot, expand, updated) = (lease.clone(), slot.clone(), expand.clone(), updated.clone());
                glib::spawn_future_local(async move {
                    let current = || slot.upgrade().is_some_and(|view| view.root().is_some());
                    let effect = lease
                        .client
                        .act(
                            PreviewActRequest {
                                page: Some(page),
                                ..PreviewActRequest::new(lease.doc, action)
                            },
                            current,
                        )
                        .await;
                    let Some(parent) = slot
                        .upgrade()
                        .and_then(|view| view.root())
                        .and_downcast::<gtk::Window>()
                    else {
                        return;
                    };
                    match effect {
                        Ok(Effect::Added {}) => updated(),
                        Ok(Effect::Ask { .. }) => expand(true),
                        Ok(Effect::Copy { text, html, rtf }) => copy(&parent.clipboard(), &text, html, rtf),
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
                            Effect::File { .. }
                            | Effect::None {}
                            | Effect::Print { .. }
                            | Effect::Review { .. }
                            | Effect::Passages { .. },
                        )
                        | Err(_) => {}
                    }
                });
            });
            controls.append(&button);
        }
        view.append(&controls);
    });
}

fn recovery_label(uri: &str) -> &'static str {
    if uri.starts_with("zotero:") {
        "preview-open-zotero"
    } else {
        "preview-open-in"
    }
}

fn peek_recovery(slot: glib::WeakRef<gtk::Box>, uri: String) -> gtk::Button {
    let button = gtk::Button::with_label(&word(recovery_label(&uri)));
    button.connect_clicked(move |_| {
        if let Some(parent) = slot
            .upgrade()
            .and_then(|view| view.root())
            .and_downcast::<gtk::Window>()
        {
            gtk::UriLauncher::new(&uri).launch(Some(&parent), gio::Cancellable::NONE, |_| {});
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

pub fn install_picker_key(app: &adw::Application) {
    let app = app.downgrade();
    glib::spawn_future_local(async move {
        let (shortcuts, _) = read_keys(&Client::standalone()).await;
        if let Some(app) = app.upgrade()
            && let Some(shortcut) = shortcuts.iter().find(|shortcut| shortcut.id == "open-preview")
            && let Some(accelerator) = crate::keys::accelerator(&shortcut.key)
        {
            app.set_accels_for_action("app.open-preview", &[&accelerator]);
        }
    });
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

pub fn append_preferences(page: &adw::PreferencesPage) {
    let page = page.downgrade();
    glib::spawn_future_local(async move {
        let (shortcuts, _) = read_keys(&Client::standalone()).await;
        let Some(page) = page.upgrade().filter(|_| !shortcuts.is_empty()) else {
            return;
        };
        let group = adw::PreferencesGroup::builder().title(word("preview-window")).build();
        for shortcut in shortcuts {
            let row = adw::ActionRow::builder().title(shortcut.title).build();
            let keys = gtk::Label::builder()
                .label(crate::keys::shown(&shortcut.key))
                .css_classes(["dim-label"])
                .build();
            row.add_suffix(&keys);
            group.add(&row);
        }
        page.add(&group);
    });
}

pub fn choose_file(app: &adw::Application) {
    let filter = gtk::FileFilter::new();
    filter.add_mime_type("application/pdf");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title(word("preview-open-window"))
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
                || {},
            );
        }
    });
}

thread_local! {
    static OPEN_READERS: RefCell<Vec<std::rc::Weak<Reader>>> = const { RefCell::new(Vec::new()) };
}

pub fn active_title() -> Option<String> {
    let reader = find_reader(|reader| reader.window.upgrade().is_some_and(|window| window.is_active()))?;
    reader.window.upgrade()?.title().map(|title| title.to_string())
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
    pub query: Option<String>,
    pub anchor: Option<(u64, PreviewAnchor)>,
    pub cite: bool,
}

impl Location {
    fn from_peek(revision: u64, anchor: PreviewAnchor, cite: bool) -> Self {
        Self {
            anchor: Some((revision, anchor)),
            cite,
            ..Default::default()
        }
    }

    fn take_citation(&mut self, doc: u64) -> Option<PreviewActRequest> {
        let (_, anchor) = self.anchor.as_ref().filter(|_| self.cite)?;
        self.cite = false;
        Some(PreviewActRequest {
            page: Some(anchor.place.page),
            ..PreviewActRequest::new(doc, Action::Cite)
        })
    }
}

pub fn open(
    app: &adw::Application,
    client: Client,
    target: PreviewTargetRequest,
    library_file: Option<String>,
    location: Location,
    picker_updated: impl Fn() + 'static,
) {
    let resolve_before_presenting = find_reader(|_| true).is_some();
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .default_width(1000)
        .default_height(780)
        .title(word("preview-window"))
        .build();
    let split = adw::OverlaySplitView::builder()
        .min_sidebar_width(155.0)
        .max_sidebar_width(225.0)
        .show_sidebar(true)
        .build();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new(&word("preview-window"), "");
    header.set_title_widget(Some(&title));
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
    header.pack_end(&cite);
    let link = gtk::Button::new();
    link.set_visible(false);
    header.pack_end(&link);
    let zotero = gtk::Button::with_label(&word("preview-open-zotero"));
    zotero.set_visible(false);
    header.pack_end(&zotero);
    let share = button("document-send-symbolic", "preview-share");
    let print = button("document-print-symbolic", "preview-print");
    let find_button = button("edit-find-symbolic", "preview-find");
    find_button.set_sensitive(false);
    let handoff = button("document-open-symbolic", "preview-open-in");
    print.set_sensitive(false);
    handoff.set_sensitive(false);
    header.pack_end(&share);
    header.pack_end(&print);
    header.pack_end(&handoff);
    header.pack_end(&find_button);

    let contents = column();
    let pages = gtk::StringList::new(&[]);
    let (page_list, thumbnails, page_selection) = page_list(&pages);
    let matches = column();
    let switcher = gtk::StackSwitcher::new();
    let stack = gtk::Stack::new();
    stack.add_titled(&scroller(&contents), Some("contents"), &word("preview-contents"));
    stack.add_titled(&scroller(&page_list), Some("pages"), &word("preview-pages"));
    stack.add_titled(&scroller(&matches), Some("matches"), &word("preview-matches"));
    switcher.set_stack(Some(&stack));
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
        .placeholder_text(word("preview-find"))
        .hexpand(true)
        .build();
    find.update_property(&[gtk::accessible::Property::Label(&word("preview-find"))]);
    let find_count = gtk::Label::new(None);
    let previous = button("go-up-symbolic", "preview-previous-match");
    let next = button("go-down-symbolic", "preview-next-match");
    for control in [
        find.clone().upcast::<gtk::Widget>(),
        find_count.clone().upcast(),
        previous.clone().upcast(),
        next.clone().upcast(),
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
    let go_to = button("go-jump-symbolic", "preview-go-to-page");
    let toolbar = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .halign(gtk::Align::Center)
        .build();
    let previous_page = button("go-up-symbolic", "preview-previous-page");
    let next_page = button("go-down-symbolic", "preview-next-page");
    toolbar.append(&previous_page);
    toolbar.append(&indicator);
    toolbar.append(&go_to);
    toolbar.append(&next_page);
    let change_selection = gtk::Box::builder()
        .spacing(design::GAP_RELATED)
        .halign(gtk::Align::Center)
        .visible(false)
        .build();
    for child in [
        find_bar.clone().upcast::<gtk::Widget>(),
        scroll.clone().upcast(),
        status.clone().upcast(),
        retry_page.clone().upcast(),
        toolbar.upcast(),
        change_selection.clone().upcast(),
    ] {
        reader_content.append(&child);
    }
    split.set_content(Some(&reader_content));
    let body = adw::ToolbarView::new();
    body.add_top_bar(&header);
    body.set_content(Some(&split));
    let layout = adw::BreakpointBin::new();
    layout.set_child(Some(&body));
    window.set_content(Some(&layout));
    let compact = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        650.0,
        adw::LengthUnit::Sp,
    ));
    compact.add_setter(&split, "collapsed", Some(&true.to_value()));
    layout.add_breakpoint(compact);
    let reader = Rc::new(Reader {
        client,
        window: window.downgrade(),
        close_handler: Cell::new(None),
        handle_key: RefCell::default(),
        title,
        split,
        scroll,
        strip: gtk::Fixed::new(),
        flow: RefCell::default(),
        jump: Cell::new(None),
        contents,
        pages,
        page_selection,
        thumbnails: tokio::sync::Semaphore::new(2),
        indicator,
        status,
        retry_page: retry_page.clone(),
        page_error: Cell::new(None),
        cite,
        link,
        linking: Cell::new(false),
        print: print.clone(),
        handoff: handoff.clone(),
        zotero,
        back,
        forward,
        change_selection,
        find_button: find_button.clone(),
        find_bar,
        find,
        find_count,
        matches,
        current_hit: Cell::new(None),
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
        selection: ReaderSelection::default(),
        history: RefCell::default(),
        picker_updated: Box::new(picker_updated),
        identity: RefCell::default(),
        follow_generation: Cell::new(0),
        page_prompt: RefCell::default(),
        page_dialog: glib::WeakRef::new(),
    });
    OPEN_READERS.with(|readers| readers.borrow_mut().push(Rc::downgrade(&reader)));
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
        }
    });
    reader.connect(sidebar, |reader| {
        reader.split.set_show_sidebar(!reader.split.shows_sidebar())
    });
    reader.connect(reader.back.clone(), |reader| reader.history(true));
    reader.connect(reader.forward.clone(), |reader| reader.history(false));
    reader.connect(reader.link.clone(), |reader| reader.act(Action::LinkReference));
    reader.connect(reader.cite.clone(), |reader| reader.act(Action::Cite));
    reader.connect(reader.zotero.clone(), |reader| reader.act(Action::Zotero));
    let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").build();
    menu.update_property(&[gtk::accessible::Property::Label(&word("preview-window"))]);
    let weak = Rc::downgrade(&reader);
    menu.set_create_popup_func(move |button| {
        if let Some(reader) = weak.upgrade() {
            button.set_menu_model(Some(&reader.command_menu()));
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
    reader.connect(share, |reader| reader.act(Action::Share));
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
    reader.connect(previous_page, |reader| reader.step_page(-1));
    reader.connect(next_page, |reader| reader.step_page(1));
    let save = gtk::Button::with_label(&word("preview-highlight"));
    reader.change_selection.append(&save);
    reader.connect(save, |reader| reader.highlight());
    for (key, action) in [
        ("preview-copy-selection", Action::Copy),
        ("preview-copy-with-citation", Action::CopyWithCitation),
        ("preview-cite-selection", Action::CiteSelection),
        ("preview-share", Action::Share),
    ] {
        let button = gtk::Button::with_label(&word(key));
        if matches!(action, Action::CopyWithCitation | Action::CiteSelection) {
            reader
                .cite
                .bind_property("sensitive", &button, "sensitive")
                .sync_create()
                .build();
        }
        reader.connect(button.clone(), move |reader| reader.act(action));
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
            reader.find_matches(entry.text().into());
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
    reader.load(target, library_file, location);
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
            alive.open.set(false);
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

    fn load(self: &Rc<Self>, target: PreviewTargetRequest, library_file: Option<String>, location: Location) {
        self.indicator.set_text(&word("preview-loading"));
        self.scroll.set_child(gtk::Widget::NONE);
        let Some(mut candidate) = self.window.upgrade() else {
            return;
        };
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let result = reader
                .client
                .request_preview_open(
                    &PreviewOpenRequest {
                        target: target.clone(),
                        library_file: library_file.clone(),
                        printed: location.printed.clone(),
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
                        let (error, uri, retry) = match other {
                            Ok(Reply::Failure {
                                error,
                                recovery_uri,
                                retry,
                                ..
                            }) => (error, recovery_uri, retry),
                            _ => ("picker-native-request-failed".into(), None, false),
                        };
                        reader.open_error(&error, uri, retry, move |reader| {
                            reader.load(target.clone(), library_file.clone(), location.clone());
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
                if existing.handle_key.borrow().as_ref() != Some(&opened.handle_key)
                    || (reader.client.picker.is_some() && reader.client.picker != existing.client.picker)
                {
                    // Keep the window, but take the controls and document owned by the new connection.
                    existing.open.set(false);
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
                    if location.anchor.is_some() || location.printed.is_some() {
                        if let Some(missing) = opened.requested_missing {
                            existing.say(&word_with("preview-no-printed-page", &[("page", &missing)]));
                        } else {
                            existing.navigate(opened.anchor.place, true);
                        }
                    }
                    existing.focus_request(location, opened.anchor);
                    reader.client.close(opened.doc).await;
                    return;
                }
            }
            reader.handle_key.replace(Some(opened.handle_key));
            reader.identity.replace(Some(opened.identity));
            crate::tray::remember_preview(opened.title.clone(), target, library_file);
            reader.doc.set(Some(opened.doc));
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
            candidate.present();
            reader.print.set_sensitive(true);
            reader.handoff.set_sensitive(true);
            reader.populate_pages();
            reader.scroll.set_child(Some(&reader.strip));
            reader.reset_flow(opened.anchor.place);
            reader.populate_contents();
            reader.saved.borrow_mut().clear();
            reader.send_action(PreviewActRequest::new(opened.doc, Action::Passages), true);
            if let Some(label) = opened.link_label {
                reader.link.set_label(&label);
                reader.send_action(PreviewActRequest::new(opened.doc, Action::RestoreLink), true);
            }
            if let Some(missing) = opened.requested_missing {
                reader.say(&word_with("preview-no-printed-page", &[("page", &missing)]));
                if let Ok(page) = missing.parse::<u32>()
                    && (1..=reader.page_count.get()).contains(&page)
                    && let Some(content) = reader.split.content().and_downcast::<gtk::Box>()
                {
                    let jump = gtk::Button::builder()
                        .halign(gtk::Align::Center)
                        .label(word_with("preview-go-to-pdf-page", &[("page", &missing)]))
                        .build();
                    let button = jump.downgrade();
                    reader.connect(jump.clone(), move |reader| {
                        if let Some(button) = button.upgrade() {
                            button.set_visible(false);
                        }
                        reader.navigate(PreviewPlace { page, y: 0 }, true);
                    });
                    content.append(&jump);
                }
            }
            reader.focus_request(location, opened.anchor);
        });
    }

    fn focus_request(self: &Rc<Self>, mut location: Location, anchor: PreviewAnchor) {
        let citation = self.doc.get().and_then(|doc| location.take_citation(doc));
        if location.anchor.is_some() {
            self.follow_generation.set(self.follow_generation.get() + 1);
            self.take_prompt();
            if let Some(dialog) = self.page_dialog.upgrade() {
                dialog.close();
            }
        }
        if let Some(quote) = anchor.quote {
            self.say(&quote);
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
        if let Some(request) = citation {
            self.send_action(request, false);
        }
    }

    async fn printed_pages(
        &self,
        doc: u64,
        label: &str,
        current: impl Fn() -> bool + Copy,
    ) -> std::io::Result<Vec<PreviewPlace>> {
        let mut places = Vec::new();
        let mut from = 0;
        loop {
            let reply = self
                .client
                .request_preview_find(
                    &PreviewFindRequest {
                        doc,
                        query: label.to_owned(),
                        mode: PreviewFindMode::PrintedPage,
                        from: Some(from),
                    },
                    current,
                )
                .await?;
            let Reply::Hits { value: found } = reply else {
                return Err(std::io::ErrorKind::InvalidData.into());
            };
            places.extend(found.hits.into_iter().map(|hit| hit.place));
            if found.done || found.searched_pages <= from {
                return Ok(places);
            }
            from = found.searched_pages;
        }
    }

    fn go_to_page(self: &Rc<Self>) {
        let (Some(doc), Some(window)) = (self.doc.get(), self.window.upgrade()) else {
            return;
        };
        let title = word("preview-go-to-page");
        let dialog = adw::AlertDialog::new(Some(&title), None);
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
            let result = reader.printed_pages(doc, &label, current).await;
            if !current() {
                return;
            }
            let Ok(mut places) = result else {
                reader.say(&word("picker-native-request-failed"));
                return;
            };
            if let [place] = places.as_slice() {
                reader.navigate(*place, true);
                return;
            }
            let missing = places.is_empty();
            let message = missing.then(|| word_with("preview-no-printed-page", &[("page", &label)]));
            if missing
                && let Ok(page) = label.parse::<u32>()
                && (1..=reader.page_count.get()).contains(&page)
            {
                places.push(PreviewPlace { page, y: 0 });
            }
            let choices = adw::AlertDialog::new(Some(&title), message.as_deref());
            choices.add_response("cancel", &word("home-cancel"));
            choices.set_close_response("cancel");
            let list = column();
            for place in places {
                let key = if missing {
                    "preview-go-to-pdf-page"
                } else {
                    "preview-pdf-page"
                };
                let button = gtk::Button::with_label(&word_with(key, &[("page", &place.page.to_string())]));
                let dialog = choices.downgrade();
                reader.connect(button.clone(), move |reader| {
                    if let Some(dialog) = dialog.upgrade() {
                        dialog.close();
                    }
                    reader.navigate(place, true);
                });
                list.append(&button);
            }
            choices.set_extra_child(Some(&scroller(&list)));
            reader.page_dialog.set(Some(&choices));
            choices.present(Some(&window));
        });
    }

    fn start_query(self: &Rc<Self>, query: &str) {
        self.show_find();
        if self.find.text() == query {
            self.find_matches(query.to_owned());
        } else {
            self.find.set_text(query);
        }
    }

    fn open_error(
        self: &Rc<Self>,
        error: &str,
        recovery_uri: Option<String>,
        can_retry: bool,
        retry: impl Fn(&Rc<Self>) + 'static,
    ) {
        if let Some(window) = self.window.upgrade().filter(|window| !window.is_visible()) {
            window.present();
        }
        self.indicator.set_text("");
        let state = adw::StatusPage::builder()
            .title(word(error))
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
        if let Some(uri) = recovery_uri {
            let button = gtk::Button::with_label(&word(recovery_label(&uri)));
            button.set_halign(gtk::Align::Center);
            self.connect(button.clone(), move |reader| {
                if let Some(window) = reader.window.upgrade() {
                    gtk::UriLauncher::new(&uri).launch(Some(&window), gio::Cancellable::NONE, |_| {});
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

    fn highlight(self: &Rc<Self>) {
        let selected = self.selection.value.borrow().as_ref().map(|selection| selection.id);
        if let (Some(doc), Some(id)) = (self.doc.get(), selected) {
            self.review(doc, id, None);
        }
    }

    /// The engine's command list as a GTK menu, with what this PDF and selection allow.
    fn command_menu(self: &Rc<Self>) -> gio::Menu {
        let menu = gio::Menu::new();
        let actions = gio::SimpleActionGroup::new();
        let (passage, document) = (gio::Menu::new(), gio::Menu::new());
        for (index, command) in self.commands.borrow().iter().enumerate() {
            if command.needs == Needs::Zotero && !self.zotero.is_visible() {
                continue;
            }
            let allowed = allows(
                command,
                self.selection.value.borrow().as_ref(),
                self.cite.is_sensitive(),
            );
            let action = gio::SimpleAction::new(&format!("command{index}"), None);
            action.set_enabled(allowed && self.doc.get().is_some());
            let (weak, run) = (Rc::downgrade(self), command.action);
            action.connect_activate(move |_, _| {
                if let Some(reader) = weak.upgrade() {
                    match run {
                        Action::Print => reader.print(),
                        Action::Highlight => reader.highlight(),
                        action => reader.act(action),
                    }
                }
            });
            actions.add_action(&action);
            let section = match command.needs {
                Needs::Selection | Needs::Text => &passage,
                Needs::Page | Needs::Zotero => &document,
            };
            section.append(Some(&command.title), Some(&format!("reader.command{index}")));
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
        popover.set_parent(&self.scroll);
        popover.set_has_arrow(false);
        popover.set_halign(gtk::Align::Start);
        popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        // The chosen command runs after the menu closes, so it leaves on the next turn.
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    fn setup_keys(reader: &Rc<Self>, body: &adw::ToolbarView) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(reader);
        key.connect_key_pressed(move |_, key, _, modifiers| {
            use gdk::{Key, ModifierType as Mod};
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
                Some("cite-page") if reader.cite.is_sensitive() => reader.act(Action::Cite),
                Some("cite-through-page") if reader.cite.is_sensitive() => reader.act(Action::CiteThrough),
                Some("sidebar") => reader.split.set_show_sidebar(!reader.split.shows_sidebar()),
                Some("print") if reader.print.is_sensitive() => reader.print(),
                Some("back") => reader.history(true),
                Some("forward") => reader.history(false),
                _ => match (key, modifiers) {
                    (Key::Up, Mod::ALT_MASK) => reader.step_page(-1),
                    (Key::Down, Mod::ALT_MASK) => reader.step_page(1),
                    (Key::Escape, m) if m.is_empty() && reader.find_bar.is_visible() => {
                        reader.find_bar.set_visible(false);
                        reader.find.set_text("");
                        reader.find_matches(String::new());
                        reader.scroll.grab_focus();
                    }
                    (Key::Menu, _) | (Key::F10, Mod::SHIFT_MASK) => {
                        reader.show_commands(f64::from(reader.scroll.width()) / 2.0, f64::from(design::GAP_RELATED));
                    }
                    (Key::Escape, m) if m.is_empty() => {
                        if let Some(window) = reader.window.upgrade() {
                            window.close();
                        }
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
            .map(|page| word_with("preview-go-to-pdf-page", &[("page", &page.to_string())]))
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
                label.set_text(&meta.indicator);
            }
            let longest = meta.width.max(meta.height).max(1) as u32;
            let scale = (144_000_000 / longest).clamp(1, 16_000);
            let tile = reader
                .client
                .texture_bytes(doc, number, scale, None, true, current)
                .await;
            if current() {
                if let Some(image) = image.upgrade()
                    && let Ok((clip, bytes)) = tile
                    && let Some(texture) = crate::preview_page::texture(clip, bytes)
                {
                    image.set_paintable(Some(&texture));
                }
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
            for item in outline.entries {
                let entry = gtk::Button::with_label(&item.title);
                entry.add_css_class("flat");
                entry.set_margin_start(item.level.min(6) as i32 * 10);
                reader.connect(entry.clone(), move |reader| reader.navigate(item.place, true));
                reader.contents.append(&entry);
            }
        });
    }

    fn navigate(self: &Rc<Self>, place: PreviewPlace, record_history: bool) {
        if self.doc.get().is_none() || !(1..=self.page_count.get()).contains(&place.page) {
            return;
        }
        let previous = self.place.get();
        if previous != place {
            self.select(None, 1, gdk::ModifierType::empty());
        }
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
            self.page_revision.set(self.page_revision.get() + 1);
            self.say("");
        }
        let page = self.flow.borrow().loaded.get(&place.page).cloned();
        if let Some(slot) = page {
            let pending = self.scale_y.replace(slot.points_to_pixels) == 0.0;
            self.indicator.set_label(&slot.indicator.borrow());
            self.indicator.set_tooltip_text(Some(&slot.description.borrow()));
            if pending || previous.page != place.page || self.jump.get().is_some() {
                self.indicator
                    .announce(&slot.indicator.borrow(), gtk::AccessibleAnnouncementPriority::Low);
            }
            self.load_text(place.page, &slot);
        } else {
            self.scale_y.set(0.0);
            self.indicator.set_label(&word("preview-page-loading"));
        }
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
        let width = (flow.width + 24).max(flow.viewport);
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
        let removed: Vec<_> = flow
            .loaded
            .keys()
            .copied()
            .filter(|number| !(flow.wanted.0..=flow.wanted.1).contains(number))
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

        if self.pages.string(number - 1).as_deref() != Some(meta.indicator.as_str()) {
            self.pages.splice(number - 1, 1, &[&meta.indicator]);
        }
        let weak = Rc::downgrade(self);
        page.connect_selection(move |from, to, presses, modifiers| {
            if let Some(reader) = weak.upgrade() {
                if reader.place.get().page != number {
                    reader.activate_place(PreviewPlace { page: number, y: 0 });
                }
                reader.select(Some((from, to)), presses, modifiers);
            }
        });
        let slot = Rc::new(PageSlot {
            page,
            points_to_pixels,
            width_millipoints: meta.width,
            indicator: RefCell::new(meta.indicator),
            description: RefCell::new(meta.description),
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
                            if range.is_some() && reader.place.get().page != number {
                                reader.activate_place(PreviewPlace { page: number, y: 0 });
                            }
                            reader.select(range, 1, gdk::ModifierType::empty());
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
        let selection = self.selection.value.borrow();
        for (&page, slot) in &self.flow.borrow().loaded {
            let (mut matches, mut active) = page_marks(page, &hits, self.current_hit.get(), selection.as_ref());
            if let Some(hit) = self.anchor_hit.borrow().as_ref().filter(|hit| hit.place.page == page) {
                active.extend_from_slice(&hit.rects);
            }
            for saved in self.saved.borrow().iter().filter(|mark| mark.page == page) {
                matches.extend_from_slice(&saved.rects);
            }
            slot.page.show_marks(matches, active);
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

    fn find_matches(self: &Rc<Self>, query: String) {
        let Some(doc) = self.doc.get() else { return };
        let move_to_first =
            (self.anchored_query.take().as_deref() != Some(query.as_str())).then(|| self.follow_generation.get());
        let generation = self.find_revision.get() + 1;
        self.find_revision.set(generation);
        self.hits.borrow_mut().clear();
        self.current_hit.set(None);
        self.draw_marks();
        self.find_count.set_text("");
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
                            mode: PreviewFindMode::Text,
                            from: Some(from),
                        },
                        current,
                    )
                    .await;
                let Ok(Reply::Hits { value: found }) = found else {
                    return;
                };
                if !current() {
                    return;
                }
                for hit in found.hits {
                    let index = reader.hits.borrow().len();
                    let button = gtk::Button::with_label(&hit.snippet);
                    button.add_css_class("flat");
                    if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        label.set_xalign(0.0);
                    }
                    reader.hits.borrow_mut().push(hit);
                    reader.connect(button.clone(), move |reader| reader.jump_match(index));
                    reader.matches.append(&button);
                }
                if move_to_first == Some(reader.follow_generation.get())
                    && reader.current_hit.get().is_none()
                    && !reader.hits.borrow().is_empty()
                {
                    reader.jump_match(0);
                } else {
                    reader.draw_marks();
                }
                reader.match_count();
                if found.done || found.searched_pages <= from {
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
        self.find_count.set_text(&if count == "0" {
            word("preview-no-matches")
        } else {
            word_with("preview-match-count", &[("index", &index), ("count", &count)])
        });
        self.find_count
            .announce(&self.find_count.text(), gtk::AccessibleAnnouncementPriority::Low);
    }

    fn select(self: &Rc<Self>, range: Option<PageRange>, presses: i32, modifiers: gdk::ModifierType) {
        let mode = match presses {
            _ if modifiers.contains(gdk::ModifierType::ALT_MASK) => PreviewSelectionMode::Region,
            2 => PreviewSelectionMode::Word,
            3.. => PreviewSelectionMode::Line,
            _ => PreviewSelectionMode::Text,
        };
        let clicked = matches!(mode, PreviewSelectionMode::Word | PreviewSelectionMode::Line);
        let extend = matches!(mode, PreviewSelectionMode::Text) && modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let points = self.selection.begin(self.place.get().page, range, clicked, extend);
        self.change_selection.set_visible(false);
        self.draw_marks();
        let (Some(doc), Some((from, to))) = (self.doc.get(), points) else {
            return;
        };
        let revision = self.page_revision.get();
        let generation = self.selection.generation.get();
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || {
                reader.open.get()
                    && reader.page_revision.get() == revision
                    && reader.selection.generation.get() == generation
            };
            let result = reader
                .client
                .request_preview_select(&PreviewSelectRequest { doc, from, to, mode }, current)
                .await;
            if current()
                && let Ok(Reply::Selection { value: selected }) = result
            {
                reader.selection.value.replace(Some(selected));
                reader.change_selection.set_visible(true);
                reader.draw_marks();
            }
        });
    }

    fn act(self: &Rc<Self>, action: Action) {
        let Some(doc) = self.doc.get() else { return };
        let selection = action_selection(action, self.selection.value.borrow().as_ref());
        self.send_action(
            PreviewActRequest {
                page: Some(self.place.get().page),
                selection,
                ..PreviewActRequest::new(doc, action)
            },
            false,
        );
    }

    fn send_action(self: &Rc<Self>, params: PreviewActRequest, quiet: bool) {
        let Some(doc) = self.doc.get() else { return };
        let proposing = matches!(
            params.action,
            Action::LinkReference
                | Action::Cite
                | Action::CiteThrough
                | Action::CiteSelection
                | Action::CopyWithCitation
        ) && self.link.is_visible();
        if proposing && self.linking.replace(true) {
            return;
        }
        let shared = if matches!(params.action, Action::Share) && params.selection.is_some() {
            self.selection
                .value
                .borrow()
                .as_ref()
                .map(|selection| selection.text.clone())
        } else {
            None
        };
        let generation = self.follow_generation.get();
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let current = || reader.open.get() && reader.doc.get() == Some(doc);
            let result = reader.client.request_preview_act(&params, current).await;
            let Some(window) = reader.window.upgrade().filter(|_| current()) else {
                return;
            };
            if proposing {
                reader.linking.set(false);
            }
            let action = params.action;
            let effect = match result {
                Ok(linked @ Reply::Linked { doc: id, .. }) if id == doc => return reader.apply_link(linked),
                Ok(Reply::Link { value }) if value.doc == doc => {
                    reader.linking.set(true);
                    let resume = link::present(reader.clone(), &window, *value).await;
                    reader.linking.set(false);
                    if resume {
                        reader.act(Action::Resume);
                    }
                    return;
                }
                _ if matches!(action, Action::RestoreLink) => return,
                Ok(Reply::Effect { value, relabeled }) => {
                    reader.relabel(relabeled);
                    value
                }
                Err(error)
                    if error
                        .get_ref()
                        .is_some_and(|cause| cause.is::<crate::engine::Refusal>()) =>
                {
                    return reader.say(&error.to_string());
                }
                Ok(Reply::Failure { error, .. }) => return reader.say(&word(&error)),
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
                Effect::Review { id, scanned, text } => reader.review(doc, id, Some((text, scanned))),
                Effect::Passages { pages, text } => {
                    let any = !pages.is_empty();
                    reader.saved.replace(pages);
                    reader.draw_marks();
                    if !quiet {
                        let dialog = adw::AlertDialog::new(Some(&word("preview-passages")), None);
                        let label = gtk::Label::builder().label(text).wrap(true).selectable(true).build();
                        let scroll = scroller(&label);
                        scroll.set_min_content_height(260);
                        dialog.set_extra_child(Some(&scroll));
                        dialog.add_response("close", &word("settings-cancel"));
                        dialog.set_close_response("close");
                        if any {
                            dialog.add_response("export", &word("preview-export-passages"));
                        }
                        if dialog.choose_future(Some(&window)).await == "export" && current() {
                            reader.act(Action::ExportPassages);
                        }
                    }
                }
                Effect::Copy { text, html, rtf } => {
                    copy(&window.clipboard(), &text, html, rtf);
                    reader.say(&word("preview-copied"));
                }
                Effect::Added {} => {
                    (reader.picker_updated)();
                }
                Effect::Uri { uri } => {
                    gtk::UriLauncher::new(&uri).launch(Some(&window), gio::Cancellable::NONE, |_| {})
                }
                Effect::File { path, name } => reader.share(&window, &path, &name, shared),
                Effect::Ask {
                    page: unknown,
                    question,
                    problem,
                } => {
                    if reader.follow_generation.get() == generation {
                        reader.ask(unknown, &question, problem.as_deref());
                    }
                }
                Effect::None {} if matches!(action, Action::Zotero) => {
                    reader.zotero.set_visible(false);
                    reader.say(&word("preview-error-unavailable"));
                }
                Effect::None {} => (),
            }
        });
    }

    fn review(self: &Rc<Self>, doc: u64, id: u64, reading: Option<(String, bool)>) {
        let Some(window) = self.window.upgrade() else { return };
        let reader = self.clone();
        glib::spawn_future_local(async move {
            let title = word(match &reading {
                Some((_, true)) => "preview-review-scan",
                Some(_) => "preview-page-text",
                None => "preview-highlight",
            });
            let dialog = adw::AlertDialog::new(Some(&title), None);
            let body = column();
            let note = gtk::Entry::builder().placeholder_text(word("preview-note")).build();
            note.update_property(&[gtk::accessible::Property::Label(&word("preview-note"))]);
            let buffer = reading.map(|(text, scan)| {
                let field = gtk::TextView::builder()
                    .editable(scan)
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .build();
                field.update_property(&[gtk::accessible::Property::Label(&title)]);
                let buffer = field.buffer();
                buffer.set_text(&text);
                let scroll = scroller(&field);
                scroll.set_min_content_height(260);
                body.append(&scroll);
                (buffer, scan)
            });
            body.append(&note);
            dialog.set_extra_child(Some(&body));
            dialog.add_response("cancel", &word("settings-cancel"));
            dialog.set_close_response("cancel");
            dialog.add_response("save", &word("preview-highlight"));
            if let Some((buffer, _)) = &buffer {
                dialog.set_response_enabled("save", false);
                let weak = dialog.downgrade();
                buffer.connect_has_selection_notify(move |buf| {
                    if let Some(dialog) = weak.upgrade() {
                        dialog.set_response_enabled("save", buf.has_selection());
                    }
                });
            }
            if dialog.choose_future(Some(&window)).await != "save" || reader.doc.get() != Some(doc) {
                return;
            }
            let mut params = PreviewActRequest {
                selection: Some(id),
                note: Some(note.text().to_string()),
                ..PreviewActRequest::new(doc, Action::Highlight)
            };
            if let Some((buffer, scan)) = buffer {
                let Some((start, end)) = buffer.selection_bounds() else {
                    return;
                };
                let units = |iter: &gtk::TextIter| buffer.text(&buffer.start_iter(), iter, true).encode_utf16().count();
                let correction = scan.then(|| buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string());
                let (Ok(start), Ok(end)) = (units(&start).try_into(), units(&end).try_into()) else {
                    return;
                };
                params.review = Some(PreviewReview { start, end, correction });
            }
            reader.send_action(params, true);
        });
    }

    fn take_prompt(&self) {
        if let Some(row) = self.page_prompt.take()
            && let Some(parent) = row.parent().and_downcast::<gtk::Box>()
        {
            parent.remove(&row);
        }
    }

    fn ask(self: &Rc<Self>, page: u32, question: &str, problem: Option<&str>) {
        self.take_prompt();
        // The number is read off that page, so it has to be in view.
        if self.place.get().page != page {
            self.navigate(PreviewPlace { page, y: 0 }, true);
        }
        let row = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .halign(gtk::Align::Center)
            .build();
        let label = gtk::Label::builder()
            .label(problem.map_or_else(|| question.to_owned(), |problem| format!("{problem}\n{question}")))
            .wrap(true)
            .build();
        let entry = gtk::Entry::new();
        entry.update_property(&[gtk::accessible::Property::Label(&label.label())]);
        let save = gtk::Button::with_label(&word("preview-use-printed-page"));
        row.append(&label);
        row.append(&entry);
        row.append(&save);
        let Some(content) = self.split.content().and_downcast::<gtk::Box>() else {
            return;
        };
        let cancel = gtk::Button::with_label(&word("settings-cancel"));
        row.append(&cancel);
        self.connect(cancel, |reader| {
            reader.take_prompt();
        });
        content.append(&row);
        self.page_prompt.replace(Some(row));
        // The button holds the field, so the field must not hold the button.
        let button = save.downgrade();
        entry.connect_activate(move |_| {
            if let Some(button) = button.upgrade() {
                button.emit_clicked();
            }
        });
        let weak = Rc::downgrade(self);
        let field = entry.clone();
        save.connect_clicked(move |_| {
            let Some(reader) = weak.upgrade() else { return };
            let Some(doc) = reader.doc.get() else { return };
            let printed = field.text().trim().to_owned();
            if printed.is_empty() {
                return;
            }
            reader.take_prompt();
            reader.send_action(
                PreviewActRequest {
                    page: Some(page),
                    printed: Some(printed),
                    ..PreviewActRequest::new(doc, Action::AnswerPage)
                },
                false,
            );
        });
        entry.grab_focus();
    }

    /// Shows the page numbers an answer changed, in the page, footer and sidebar.
    fn relabel(&self, pages: Vec<PageMeta>) {
        for value in pages {
            if let Some(slot) = self.flow.borrow().loaded.get(&value.page) {
                slot.indicator.replace(value.indicator.clone());
                slot.description.replace(value.description.clone());
                slot.page.widget.update_property(&[
                    gtk::accessible::Property::Label(&value.indicator),
                    gtk::accessible::Property::Description(&value.description),
                ]);
            }
            if value.page > 0 && value.page <= self.pages.n_items() {
                self.pages.splice(value.page - 1, 1, &[&value.indicator]);
            }
            if self.place.get().page == value.page {
                self.indicator.set_label(&value.indicator);
                self.indicator.set_tooltip_text(Some(&value.description));
            }
        }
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

    fn share(self: &Rc<Self>, window: &adw::ApplicationWindow, path: &str, name: &str, selection: Option<String>) {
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
        if let Some(text) = selection {
            if name.ends_with(".bmp") {
                let picture = gtk::Picture::for_file(&file);
                picture.set_height_request(200);
                view.append(&picture);
            } else {
                let preview = gtk::Label::builder().label(text).wrap(true).selectable(true).build();
                let scroll = scroller(&preview);
                scroll.set_min_content_height(160);
                view.append(&scroll);
            }
        }
        let save = gtk::Button::with_label(&word("preview-save-as"));
        view.append(&save);
        let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        let staged = file.clone();
        drag.connect_prepare(move |_, _, _| {
            let files = gdk::FileList::from_array(std::slice::from_ref(&staged));
            Some(gdk::ContentProvider::for_value(&files.to_value()))
        });
        label.add_controller(drag);
        let save_file = file.clone();
        let window_weak = window.downgrade();
        let name = name.to_owned();
        let weak = Rc::downgrade(self);
        save.connect_clicked(move |_| {
            let Some(window) = window_weak.upgrade() else { return };
            let dialog = gtk::FileDialog::builder().initial_name(&name).modal(true).build();
            let file = save_file.clone();
            let weak = weak.clone();
            dialog.save(Some(&window), gio::Cancellable::NONE, move |destination| {
                if let Ok(destination) = destination {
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
                }
            });
        });
        body.set_content(Some(&view));
        share.set_child(Some(&body));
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
        .build();
    button.update_property(&[gtk::accessible::Property::Label(&label)]);
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::preview::PreviewSelectionPage as SelectionPage;

    #[test]
    fn peek_cites_the_anchor_page_on_the_receiving_document_only_when_requested() {
        let anchor = PreviewAnchor {
            revision: ibis_core::contract::Fingerprint::of_bytes(b"atlas"),
            place: PreviewPlace { page: 7, y: 2500 },
            quote: None,
            hit: None,
        };
        let mut open = Location::from_peek(3, anchor.clone(), false);
        assert!(open.take_citation(9).is_none());
        let mut cite = Location::from_peek(3, anchor, true);
        let action = cite.take_citation(9).unwrap();
        assert!(cite.take_citation(9).is_none());
        assert!(matches!(action.action, Action::Cite));
        assert_eq!((action.doc, action.page, action.selection), (9, Some(7), None));
    }

    #[test]
    fn manual_zoom_keeps_its_width_until_reset() {
        assert_eq!(page_width(836, None), 800);
        assert_eq!(page_width(1036, None), 1000);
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
        };
        let hits = [hit(1, 4), hit(2, 7), hit(2, 12)];
        let selection = Selection {
            id: 1,
            text: String::new(),
            from: None,
            to: None,
            unknown_page: None,
            rects_by_page: vec![SelectionPage {
                page: 1,
                rects: vec![rect(2)],
            }],
        };
        assert_eq!(action_selection(Action::Share, None), None);
        assert_eq!(action_selection(Action::Share, Some(&selection)), Some(1));
        assert_eq!(action_selection(Action::Cite, Some(&selection)), None);
        let marks = |page, hits: &[Hit]| page_marks(page, hits, Some(1), Some(&selection));
        assert_eq!(marks(2, &hits), (vec![rect(12)], vec![rect(7)]));
        assert_eq!(marks(1, &hits), (vec![rect(4)], vec![rect(2)]));
        assert_eq!(marks(1, &[]), (vec![], vec![rect(2)]));
        assert_eq!(marks(2, &[]), (vec![], vec![]));
    }

    #[test]
    fn a_menu_command_waits_for_the_selection_and_reference_it_needs() {
        let mut selection = Selection {
            id: 1,
            text: "Map".into(),
            from: None,
            to: None,
            unknown_page: None,
            rects_by_page: vec![],
        };
        let command = |needs, cites| Command {
            action: Action::Copy,
            title: String::new(),
            needs,
            cites,
        };
        assert!(allows(&command(Needs::Page, false), None, false));
        assert!(!allows(&command(Needs::Selection, false), None, true));
        assert!(!allows(&command(Needs::Text, true), Some(&selection), false));
        assert!(allows(&command(Needs::Text, true), Some(&selection), true));
        selection.text.clear();
        assert!(!allows(&command(Needs::Text, false), Some(&selection), true));
        assert!(allows(&command(Needs::Selection, false), Some(&selection), false));
        // A click selects a word without moving; a still press that is no click clears.
        let state = ReaderSelection::default();
        assert!(state.begin(1, Some(((5, 6), (5, 6))), true, false).is_some());
        assert!(state.begin(1, Some(((5, 6), (5, 6))), false, false).is_none());
    }

    #[test]
    fn clearing_a_selection_restores_pdf_sharing_and_rejects_late_results() {
        let state = ReaderSelection::default();
        for gesture in [None, Some(((5, 6), (5, 6)))] {
            assert!(state.begin(1, Some(((5, 6), (7, 8))), false, false).is_some());
            state.value.replace(Some(Selection {
                id: 42,
                text: "Map".into(),
                from: None,
                to: None,
                unknown_page: None,
                rects_by_page: vec![],
            }));
            let pending = state.generation.get();
            assert_eq!(action_selection(Action::Share, state.value.borrow().as_ref()), Some(42));
            assert!(state.begin(1, gesture, false, true).is_none());
            assert_ne!(pending, state.generation.get());
            assert!(state.anchor.get().is_none());
            assert_eq!(action_selection(Action::Share, state.value.borrow().as_ref()), None);
        }
    }
}
