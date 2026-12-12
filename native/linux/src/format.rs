use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormat, PickerFormatGroup, PickerFormatMenuRequest,
    PickerFormatPreviewRequest, PickerFormatPreviewResult, PickerFormatScope, PickerState, PickerWhyFormat,
    PickerWhyFormatRequest,
};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// What choosing in the format menu asks for.
pub enum Choice {
    /// This citation only; `None` goes back to the usual format.
    Once(Option<String>),
    /// Remember or forget the format for the app the picker was summoned over.
    Remember(PickerChangeFormatRequest),
}

/// The format chooser (docs/patterns.md): searchable, suggested and recent
/// formats first, one "Remember for this app" choice. It opens inline in the
/// picker's middle, as on the Mac and Windows: the list on the leading side,
/// this citation's preview page beside it; the format button folds it away.
type Toggled = Box<dyn Fn(bool)>;

pub struct Selector {
    pub button: gtk::Button,
    button_label: gtk::Label,
    button_arrow: gtk::Image,
    action: gio::SimpleAction,
    /// The inline chooser: the menu, or Why This Format in its place.
    pub page: gtk::Stack,
    menu: gtk::Box,
    open: Cell<bool>,
    toggled: RefCell<Option<Toggled>>,
    opened: RefCell<Option<Box<dyn Fn()>>>,
    why: gtk::Button,
    find: gtk::SearchEntry,
    remember: gtk::CheckButton,
    /// Set while the engine's state moves the Remember tick, so it sends nothing.
    syncing: Cell<bool>,
    choices: gtk::Box,
    no_matches: gtk::Label,
    /// Share formats from the opening catalogue stay ineligible for Remember.
    once_only: RefCell<HashSet<String>>,
    /// The preview page: the sentence with this citation, then the entry under its heading.
    preview: gtk::Label,
    preview_title: gtk::Label,
    entry_heading: gtk::Label,
    entry: gtk::Label,
    highlighted: RefCell<Option<String>>,
    restore_focus: RefCell<Option<String>>,
    generation: Cell<u64>,
    menu_loaded: Cell<bool>,
    revision: Cell<u64>,
    scope: RefCell<Option<PickerFormatScope>>,
    format: RefCell<Option<String>>,
}

/// What the preview page shows for the highlighted format.
pub struct Sample {
    pub citation: String,
    pub citation_label: String,
    pub entry: Option<(String, String)>,
    pub sample: Option<ibis_core::contract::picker::PickerFormatSample>,
}

impl Sample {
    pub fn from_result(result: PickerFormatPreviewResult) -> Option<Self> {
        let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let citation = result.citation?;
        Some(Self {
            citation: flat(&citation.text),
            citation_label: citation.label,
            entry: result.entry.map(|entry| (entry.label, entry.text)),
            sample: result.sample,
        })
    }
}

impl Selector {
    pub fn new(_search: &gtk::Entry) -> Rc<Self> {
        let button_label = gtk::Label::new(Some(&crate::word("picker-native-format")));
        let button_arrow = gtk::Image::from_icon_name("pan-up-symbolic");
        let face = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        face.append(&button_label);
        face.append(&button_arrow);
        let button = gtk::Button::builder().child(&face).sensitive(false).build();
        let action = gio::SimpleAction::new_stateful("choice", Some(glib::VariantTy::STRING), &"".to_variant());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        let find = gtk::SearchEntry::builder()
            .placeholder_text(crate::word("palette-search-formats"))
            .hexpand(true)
            .build();
        find.update_property(&[gtk::accessible::Property::Label(&crate::word("palette-search-formats"))]);
        let why = gtk::Button::builder()
            .icon_name("help-about-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular"])
            .build();
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&find);
        top.append(&why);
        let remember = gtk::CheckButton::builder().visible(false).build();
        let choices = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.append(&choices);
        let no_matches = gtk::Label::builder()
            .label(crate::word("palette-no-formats"))
            .xalign(0.0)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        list.append(&no_matches);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .build();
        column.append(&top);
        column.append(&remember);
        column.append(&scrolled);
        // The preview page: the highlighted format's name, then a page with the sentence that cites and
        // the entry under its heading, as the Mac and Windows draw it.
        let page_label = |classes: &[&str]| {
            gtk::Label::builder()
                .xalign(0.0)
                .yalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(false)
                .css_classes(classes.to_vec())
                .build()
        };
        let preview_title = page_label(&["heading"]);
        preview_title.set_text(&crate::word("picker-native-format-preview"));
        let preview = page_label(&["ibis-sample"]);
        let entry_heading = page_label(&["ibis-sample", "ibis-sample-heading"]);
        let entry = page_label(&["ibis-sample"]);
        entry_heading.set_visible(false);
        entry.set_visible(false);
        let sheet = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(crate::layout_tokens::design::GAP_RELATED)
            .css_classes(["card", "ibis-sample-page"])
            .build();
        sheet.append(&preview);
        sheet.append(&entry_heading);
        sheet.append(&entry);
        let paper = gtk::ScrolledWindow::builder()
            .child(&sheet)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .build();
        let side = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(crate::layout_tokens::design::GAP_RELATED)
            .width_request(280)
            .build();
        side.append(&preview_title);
        side.append(&paper);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(crate::layout_tokens::design::GAP_SECTION)
            .margin_top(crate::layout_tokens::design::GAP_RELATED)
            .margin_bottom(crate::layout_tokens::design::GAP_RELATED)
            .margin_start(crate::layout_tokens::design::GAP_GROUP)
            .margin_end(crate::layout_tokens::design::GAP_GROUP)
            .build();
        content.append(&column);
        content.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        content.append(&side);
        content.insert_action_group("format", Some(&actions));
        // Typing anywhere in the chooser searches it.
        find.set_key_capture_widget(Some(&content));
        let page = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::None)
            .vhomogeneous(false)
            .build();
        page.add_named(&content, Some("menu"));
        let selector = Rc::new(Self {
            button,
            button_label,
            button_arrow,
            action,
            page,
            menu: content,
            open: Cell::new(false),
            toggled: RefCell::default(),
            opened: RefCell::default(),
            why,
            find,
            remember,
            syncing: Cell::default(),
            choices,
            no_matches,
            once_only: RefCell::default(),
            preview,
            preview_title,
            entry_heading,
            entry,
            highlighted: RefCell::default(),
            restore_focus: RefCell::default(),
            generation: Cell::default(),
            menu_loaded: Cell::default(),
            revision: Cell::default(),
            scope: RefCell::default(),
            format: RefCell::default(),
        });
        selector.button.connect_clicked(glib::clone!(
            #[weak]
            selector,
            move |_| {
                if !selector.dismiss() {
                    selector.popup();
                }
            }
        ));
        // Invalidate on every edit, even while GtkSearchEntry debounces the next request.
        selector.find.connect_changed(glib::clone!(
            #[weak]
            selector,
            move |_| {
                selector.restore_focus.take();
                selector.clear_menu();
            }
        ));
        selector.find.connect_stop_search(glib::clone!(
            #[weak]
            selector,
            move |_| {
                selector.dismiss();
            }
        ));
        // Return picks the first format the search leaves; Down moves into the list.
        selector.find.connect_activate(glib::clone!(
            #[weak]
            selector,
            move |_| {
                if let Some(option) = selector.options().first() {
                    option.activate_action("format.choice", option.action_target_value().as_ref()).ok();
                }
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            selector,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key == gtk::gdk::Key::Down
                    && let Some(option) = selector.options().first()
                {
                    option.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        selector.find.add_controller(keys);
        selector
    }

    /// Main swaps the picker's middle when the chooser opens or closes.
    pub fn connect_toggled(&self, toggled: impl Fn(bool) + 'static) {
        self.toggled.replace(Some(Box::new(toggled)));
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// Opens the chooser on the current format, so the arrow keys start from it.
    pub fn popup(&self) {
        if self.open.get() || !self.button.is_sensitive() {
            return;
        }
        self.open.set(true);
        self.page.set_visible_child_name("menu");
        self.button_arrow.set_icon_name(Some("pan-down-symbolic"));
        self.button.add_css_class("ibis-open");
        if let Some(toggled) = self.toggled.borrow().as_ref() {
            toggled(true);
        }
        self.restore_focus.replace(self.format.borrow().clone());
        self.find.grab_focus();
        if let Some(opened) = self.opened.borrow().as_ref() {
            opened();
        }
    }

    pub fn connect_menu(&self, read: impl Fn() + Clone + 'static) {
        self.opened.replace(Some(Box::new(read.clone())));
        self.find.connect_search_changed(move |_| read());
    }

    pub fn connect_select(self: &Rc<Self>, select: impl Fn(Choice) + 'static) {
        let select = Rc::new(select);
        let chooser = Rc::downgrade(self);
        let chosen = Rc::clone(&select);
        self.action.connect_activate(move |_, value| {
            if let Some(id) = value.and_then(glib::Variant::str) {
                if let Some(chooser) = chooser.upgrade() {
                    chooser.dismiss();
                }
                chosen(Choice::Once(Some(id.to_owned())));
            }
        });
        let selector = Rc::downgrade(self);
        self.remember.connect_toggled(move |remember| {
            let Some(selector) = selector.upgrade() else { return };
            if selector.syncing.get() {
                return;
            }
            let (Some(expected), Some(format)) = (selector.scope.borrow().clone(), selector.format.borrow().clone())
            else {
                return;
            };
            selector.dismiss();
            select(Choice::Remember(if remember.is_active() {
                PickerChangeFormatRequest::Remember { expected, format }
            } else {
                PickerChangeFormatRequest::Forget { expected }
            }));
        });
    }

    fn options(&self) -> Vec<gtk::Button> {
        let mut options = Vec::new();
        let mut child = self.choices.first_child();
        while let Some(widget) = child {
            if let Some(option) = widget.downcast_ref::<gtk::Button>() {
                options.push(option.clone());
            }
            child = widget.next_sibling();
        }
        options
    }

    fn clear_menu(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.menu_loaded.set(false);
        self.highlighted.take();
        self.no_matches.set_visible(false);
        self.reset_preview();
        if self.showing_menu() && self.options().iter().any(|option| option.has_focus()) {
            self.find.grab_focus();
        }
        while let Some(child) = self.choices.first_child() {
            self.choices.remove(&child);
        }
    }

    /// Folds the chooser away. False when it was not open.
    pub fn dismiss(&self) -> bool {
        if !self.open.replace(false) {
            return false;
        }
        self.button_arrow.set_icon_name(Some("pan-up-symbolic"));
        self.button.remove_css_class("ibis-open");
        if let Some(why) = self.page.child_by_name("why") {
            self.page.remove(&why);
        }
        self.find.set_text("");
        self.restore_focus.take();
        self.clear_menu();
        if let Some(toggled) = self.toggled.borrow().as_ref() {
            toggled(false);
        }
        true
    }

    pub fn connect_why(&self, explain: impl Fn() + 'static) {
        self.why.connect_clicked(move |_| explain());
    }

    pub fn why_request(&self) -> Option<PickerWhyFormatRequest> {
        (self.why.is_sensitive() && self.showing_menu()).then(|| PickerWhyFormatRequest {
            revision: self.revision.get(),
        })
    }

    fn showing_menu(&self) -> bool {
        self.open.get() && self.page.visible_child().as_ref() == Some(self.menu.upcast_ref::<gtk::Widget>())
    }

    pub fn show_why(
        &self,
        request: PickerWhyFormatRequest,
        why: PickerWhyFormat,
        use_once: impl Fn(Option<String>) + Clone + 'static,
        make_default: impl Fn(PickerChangeFormatRequest) + Clone + 'static,
    ) {
        if self
            .why_request()
            .is_none_or(|active| active.revision != request.revision)
        {
            return;
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        let label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .build()
        };
        let title = label(&why.title);
        title.add_css_class("title-4");
        content.append(&title);
        content.append(&label(&why.reason));
        for option in why.options {
            content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            let name = label(&option.name);
            name.add_css_class("heading");
            content.append(&name);
            let context = label(&option.label);
            context.add_css_class("dim-label");
            content.append(&context);
            let preview = label(
                &option
                    .text
                    .unwrap_or_else(|| crate::word("picker-native-format-preview-unavailable")),
            );
            preview.set_selectable(true);
            content.append(&preview);
            let buttons = gtk::Box::new(gtk::Orientation::Vertical, 6);
            buttons.set_halign(gtk::Align::Start);
            if let Some(once) = option.use_once {
                let button = gtk::Button::with_label(&why.use_once_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = format)]
                    self.button,
                    #[strong]
                    use_once,
                    move |_| {
                        format.emit_clicked();
                        use_once(once.id.clone());
                    }
                ));
                buttons.append(&button);
            }
            if let Some(request) = option.make_default {
                let button = gtk::Button::with_label(&why.make_default_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = format)]
                    self.button,
                    #[strong]
                    make_default,
                    move |_| {
                        format.emit_clicked();
                        make_default(request.clone());
                    }
                ));
                buttons.append(&button);
            }
            if buttons.first_child().is_some() {
                content.append(&buttons);
            }
        }
        let comparison = gtk::ScrolledWindow::builder()
            .child(&content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        if let Some(old) = self.page.child_by_name("why") {
            self.page.remove(&old);
        }
        self.page.add_named(&comparison, Some("why"));
        self.page.set_visible_child(&comparison);
        comparison.grab_focus();
    }

    pub fn load(&self, formats: &[PickerFormat]) {
        self.dismiss();
        self.once_only.replace(
            formats
                .iter()
                .filter(|entry| entry.once_only)
                .map(|entry| entry.id.clone())
                .collect(),
        );
    }

    pub fn menu_request(&self) -> Option<(u64, PickerFormatMenuRequest)> {
        (self.showing_menu() && !self.menu_loaded.get()).then(|| {
            (
                self.generation.get(),
                PickerFormatMenuRequest {
                    query: self.find.text().to_string(),
                    revision: self.revision.get(),
                },
            )
        })
    }

    pub fn show_menu(
        self: &Rc<Self>,
        generation: u64,
        request: &PickerFormatMenuRequest,
        groups: Vec<PickerFormatGroup>,
        preview: impl Fn() + 'static,
    ) {
        if self.menu_request().is_none_or(|(current, active)| {
            current != generation || active.revision != request.revision || active.query != request.query
        }) {
            return;
        }
        self.menu_loaded.set(true);
        let restore = self.restore_focus.take();
        let preview = Rc::new(preview);
        let mut focus = None;
        for group in groups {
            self.choices.append(&heading(&group.label));
            for entry in group.formats {
                let option = self.option(&entry.id, &entry.name, &preview);
                self.choices.append(&option);
                if restore.as_ref() == Some(&entry.id) {
                    focus = Some(option);
                }
            }
        }
        self.no_matches.set_visible(self.choices.first_child().is_none());
        self.reset_preview();
        if let Some(option) = focus
            && (self.find.has_focus() || self.find.focus_child().is_some())
        {
            option.grab_focus();
        }
    }

    fn option(self: &Rc<Self>, id: &str, name: &str, preview: &Rc<impl Fn() + 'static>) -> gtk::Button {
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            // One line per style, shortened in the middle so the edition and variant at the end stay
            // readable; the tooltip and accessible name carry the whole name, as on the Mac.
            .hexpand(true)
            .single_line_mode(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        // The format in use carries a checkmark at the row's end, as GNOME's own choice lists do.
        let current = self.format.borrow().as_deref() == Some(id);
        let check = gtk::Image::builder()
            .icon_name("object-select-symbolic")
            .opacity(if current { 1.0 } else { 0.0 })
            .build();
        check.set_accessible_role(gtk::AccessibleRole::Presentation);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.append(&label);
        line.append(&check);
        let option = gtk::Button::builder()
            .child(&line)
            .tooltip_text(name)
            .css_classes(["flat", "ibis-menu-item"])
            .action_name("format.choice")
            .action_target(&id.to_variant())
            .build();
        option.update_property(&[gtk::accessible::Property::Label(name)]);
        if current {
            option.update_state(&[gtk::accessible::State::Selected(Some(true))]);
        }
        self.track_choice(&option, id, preview);
        option
    }

    fn track_choice(self: &Rc<Self>, option: &gtk::Button, id: &str, preview: &Rc<impl Fn() + 'static>) {
        let enter = {
            let (selector, id, preview) = (Rc::downgrade(self), id.to_owned(), Rc::clone(preview));
            move || {
                let Some(selector) = selector.upgrade() else { return };
                if selector.highlighted.borrow().as_deref() != Some(&id) {
                    selector.highlighted.replace(Some(id.clone()));
                    selector.reset_preview();
                    preview();
                }
            }
        };
        let leave = {
            let (selector, id) = (Rc::downgrade(self), id.to_owned());
            move || {
                let Some(selector) = selector.upgrade() else { return };
                if selector.highlighted.borrow().as_deref() == Some(&id) {
                    selector.highlighted.take();
                    selector.reset_preview();
                }
            }
        };
        let focus = gtk::EventControllerFocus::new();
        let pointer = gtk::EventControllerMotion::new();
        let (focus_enter, focus_leave) = (enter.clone(), leave.clone());
        focus.connect_enter(move |_| focus_enter());
        focus.connect_leave(move |_| focus_leave());
        pointer.connect_enter(move |_, _, _| enter());
        pointer.connect_leave(move |_| leave());
        option.add_controller(focus);
        option.add_controller(pointer);
    }

    fn reset_preview(&self) {
        self.preview.set_tooltip_text(None);
        let message = if self.no_matches.is_visible() {
            "picker-native-format-preview-unavailable"
        } else {
            "picker-native-format-preview"
        };
        self.preview.set_text(&crate::word(message));
        self.preview_title.set_text(&crate::word("picker-native-format-preview"));
        self.entry_heading.set_visible(false);
        self.entry.set_visible(false);
    }

    pub fn preview_request(&self) -> Option<(u64, PickerFormatPreviewRequest)> {
        self.highlighted
            .borrow()
            .as_ref()
            .filter(|_| self.showing_menu())
            .map(|id| {
                (
                    self.generation.get(),
                    PickerFormatPreviewRequest {
                        id: id.clone(),
                        revision: self.revision.get(),
                    },
                )
            })
    }

    pub fn show_preview(&self, generation: u64, request: &PickerFormatPreviewRequest, shown: Option<Sample>) {
        if !self.preview_request().is_some_and(|(current, active)| {
            current == generation && active.revision == request.revision && active.id == request.id
        }) {
            return;
        }
        let name = self
            .options()
            .into_iter()
            .find(|option| {
                option
                    .action_target_value()
                    .and_then(|value| value.str().map(|id| id == request.id))
                    == Some(true)
            })
            .and_then(|option| option.tooltip_text());
        self.preview_title
            .set_text(name.as_deref().unwrap_or(&crate::word("picker-native-format-preview")));
        let Some(shown) = shown else {
            self.preview.set_tooltip_text(None);
            self.preview
                .set_text(&crate::word("picker-native-format-preview-unavailable"));
            self.entry_heading.set_visible(false);
            self.entry.set_visible(false);
            return;
        };
        self.preview.set_tooltip_text(Some(&shown.citation));
        // The engine's invented sentence around the citation, or its note mark with the note below;
        // without one, the citation under its own label.
        match &shown.sample {
            Some(sample) if sample.note_mark.is_some() => {
                let mark = sample.note_mark.as_deref().unwrap_or_default();
                self.preview.set_text(&format!("{}{mark}{}\n\n{mark} {}", sample.before, sample.after, shown.citation));
            }
            Some(sample) => {
                self.preview
                    .set_text(&format!("{} {}{}", sample.before, shown.citation, sample.after));
            }
            None if shown.citation_label.is_empty() => self.preview.set_text(&shown.citation),
            None => self
                .preview
                .set_text(&format!("{}\n{}", shown.citation_label, shown.citation)),
        }
        let heading = shown
            .sample
            .as_ref()
            .and_then(|sample| sample.heading.clone())
            .or_else(|| shown.entry.as_ref().map(|(label, _)| label.clone()));
        let entry = shown.entry.as_ref().map(|(_, text)| text.clone());
        self.entry_heading.set_text(heading.as_deref().unwrap_or_default());
        self.entry_heading.set_visible(entry.is_some() && heading.is_some());
        self.entry.set_text(entry.as_deref().unwrap_or_default());
        self.entry.set_visible(entry.is_some());
    }

    pub fn confirm(&self, state: &PickerState) -> bool {
        let (screen, revision) = (&state.screen, state.revision);
        let changed = self.revision.replace(revision) != revision;
        if changed {
            if self.open.get() && !self.showing_menu() {
                self.page.set_visible_child(&self.menu);
            }
            let focused = self.options().into_iter().find(|option| option.has_focus());
            if let Some(option) = focused.and_then(|option| option.action_target_value()) {
                self.restore_focus.replace(option.str().map(str::to_owned));
            }
            self.clear_menu();
        }
        if let Some(why) = action(screen, PickerActionId::WhyFormat) {
            self.why.set_tooltip_text(Some(&why.label));
            self.why
                .update_property(&[gtk::accessible::Property::Label(&why.label)]);
            self.why.set_visible(why.enabled);
            self.why.set_sensitive(why.enabled);
        }
        self.action.set_state(&state.format.clone().unwrap_or_default().to_variant());
        self.scope.replace(state.format_scope.clone());
        self.format.replace(state.format.clone());
        // One Remember choice for an app the picker can name, unless a project chose the format.
        let owner = screen
            .format_owner
            .as_deref()
            .filter(|_| state.format_scope.as_ref().is_some_and(|scope| scope.project.is_none()));
        if let Some(owner) = owner {
            self.remember
                .set_label(Some(&crate::word_with("picker-native-remember-format", &[("app", owner)])));
        }
        let once_only = state
            .format
            .as_deref()
            .is_none_or(|id| self.once_only.borrow().contains(id));
        self.syncing.set(true);
        self.remember
            .set_active(screen.remembered_format_owner.is_some() && !state.format_held);
        self.syncing.set(false);
        self.remember.set_visible(owner.is_some());
        self.remember.set_sensitive(!once_only || self.remember.is_active());
        self.button_label.set_text(&screen.format_name);
        self.button
            .set_sensitive(action(screen, PickerActionId::Format).is_some_and(|action| action.enabled));
        self.button.set_tooltip_text(screen.format_context.as_deref());
        self.button
            .update_property(&[gtk::accessible::Property::Label(&screen.format_accessibility_label)]);
        changed && self.showing_menu()
    }
}

fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["caption-heading", "dim-label", "ibis-menu-heading"])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn format_menu_and_preview_ignore_stale_queries_revisions_and_closed_chooser() {
        use ibis_core::contract::picker::PickerFormatOption;

        let search = gtk::Entry::new();
        let selector = Selector::new(&search);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&selector.button);
        column.append(&selector.page);
        let window = gtk::Window::builder().child(&column).build();
        let sample = |citation: &str| {
            Some(Sample {
                citation: citation.to_owned(),
                citation_label: String::new(),
                entry: None,
                sample: None,
            })
        };
        let groups = || {
            vec![PickerFormatGroup {
                label: "Citation keys".to_owned(),
                formats: vec![PickerFormatOption {
                    id: "pandoc".to_owned(),
                    name: "Pandoc".to_owned(),
                    pinned: false,
                    can_remember: false,
                }],
            }]
        };
        selector.button.set_sensitive(true);
        window.present();
        selector.popup();
        let (generation, request) = selector.menu_request().expect("an open menu");
        selector.revision.set(request.revision + 1);
        selector.show_menu(generation, &request, groups(), || {});
        assert!(selector.options().is_empty(), "an old revision replaced the choices");

        let (generation, request) = selector.menu_request().unwrap();
        selector.show_menu(generation, &request, groups(), || {});
        selector.options()[0].grab_focus();
        let (generation, preview) = selector.preview_request().expect("a focused format");
        assert_eq!(preview.id, "pandoc");
        selector.show_preview(generation, &preview, sample("[@invented]"));
        assert_eq!(selector.preview.text(), "[@invented]");
        let older = PickerFormatPreviewRequest {
            id: preview.id.clone(),
            revision: preview.revision - 1,
        };
        selector.show_preview(generation, &older, sample("old citation"));
        assert_eq!(selector.preview.text(), "[@invented]");

        selector.find.set_text("zzqxv");
        assert!(selector.options().is_empty(), "choices remained active while searching");
        selector.show_preview(generation, &preview, sample("late citation"));
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview"));
        let (empty_generation, empty) = selector.menu_request().unwrap();
        selector.show_menu(empty_generation, &empty, Vec::new(), || {});
        assert!(selector.no_matches.is_visible());
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview-unavailable"));

        selector.find.set_text("pandoc");
        selector.find.set_text("");
        selector.show_menu(generation, &request, groups(), || {});
        assert!(
            selector.options().is_empty(),
            "returning to a query accepted its earlier reply"
        );
        let (generation, request) = selector.menu_request().unwrap();
        assert!(!selector.no_matches.is_visible());
        assert!(selector.dismiss());
        selector.show_menu(generation, &request, groups(), || {});
        assert!(selector.options().is_empty(), "the closed chooser accepted a reply");
        window.close();
    }
}
