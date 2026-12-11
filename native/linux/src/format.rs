use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormat, PickerFormatGroup, PickerFormatMenuRequest,
    PickerFormatPreviewRequest, PickerFormatScope, PickerState, PickerWhyFormat, PickerWhyFormatRequest,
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

/// The format popover (docs/design/layout.md): searchable, suggested and
/// recent formats first, one "Remember for this app" choice, and never
/// taller than the picker.
pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
    popover: gtk::Popover,
    menu: gtk::Box,
    why: gtk::Button,
    find: gtk::SearchEntry,
    remember: gtk::CheckButton,
    /// Set while the engine's state moves the Remember tick, so it sends nothing.
    syncing: Cell<bool>,
    scrolled: gtk::ScrolledWindow,
    choices: gtk::Box,
    no_matches: gtk::Label,
    /// Share formats from the opening catalogue stay ineligible for Remember.
    once_only: RefCell<HashSet<String>>,
    preview: gtk::Label,
    highlighted: RefCell<Option<String>>,
    restore_focus: RefCell<Option<String>>,
    generation: Cell<u64>,
    menu_loaded: Cell<bool>,
    revision: Cell<u64>,
    scope: RefCell<Option<PickerFormatScope>>,
    format: RefCell<Option<String>>,
    line_height: i32,
}

impl Selector {
    pub fn new(search: &gtk::Entry) -> Rc<Self> {
        let button = gtk::MenuButton::builder()
            .label(crate::word("picker-native-format"))
            .direction(gtk::ArrowType::Up)
            .sensitive(false)
            .build();
        let action = gio::SimpleAction::new_stateful("choice", Some(glib::VariantTy::STRING), &"".to_variant());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        button.insert_action_group("format", Some(&actions));
        let (_, line_height) = search.create_pango_layout(Some("Mg")).pixel_size();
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
        let preview = gtk::Label::builder()
            .label(crate::word("picker-native-format-preview"))
            .xalign(0.0)
            .yalign(0.0)
            .wrap(true)
            .lines(2)
            .height_request(2 * line_height)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(32)
            .max_width_chars(40)
            .css_classes(["dim-label"])
            .build();
        let remember = gtk::CheckButton::builder()
            .visible(false)
            .css_classes(["ibis-menu-item"])
            .build();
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
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .max_content_height(7 * line_height)
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .width_request(320)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        content.append(&top);
        content.append(&preview);
        content.append(&remember);
        content.append(&scrolled);
        // Typing anywhere in the menu searches it.
        find.set_key_capture_widget(Some(&content));
        let popover = gtk::Popover::builder().child(&content).build();
        button.set_popover(Some(&popover));
        let selector = Rc::new(Self {
            button,
            action,
            popover,
            menu: content,
            why,
            find,
            remember,
            syncing: Cell::default(),
            scrolled,
            choices,
            no_matches,
            once_only: RefCell::default(),
            preview,
            highlighted: RefCell::default(),
            restore_focus: RefCell::default(),
            generation: Cell::default(),
            menu_loaded: Cell::default(),
            revision: Cell::default(),
            scope: RefCell::default(),
            format: RefCell::default(),
            line_height,
        });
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
        // Open on the current format, so the arrow keys start from it, and
        // never taller than the picker.
        selector.popover.connect_show(glib::clone!(
            #[weak]
            selector,
            move |_| {
                // Start at the button's leading edge, as the bar's other menus do, so the popover
                // stays over the picker rather than hanging past its side.
                let width = selector.popover.measure(gtk::Orientation::Horizontal, -1).1;
                let shift = (width - selector.button.width()).max(0) / 2;
                let rtl = WidgetExt::direction(&selector.button) == gtk::TextDirection::Rtl;
                selector.popover.set_offset(if rtl { -shift } else { shift }, 0);
                if let Some(root) = selector.button.root() {
                    let room = root.height() - 10 * selector.line_height;
                    selector
                        .scrolled
                        .set_max_content_height(room.clamp(3 * selector.line_height, 9 * selector.line_height));
                }
                selector.restore_focus.replace(selector.format.borrow().clone());
                selector.find.grab_focus();
            }
        ));
        selector.popover.connect_closed(glib::clone!(
            #[weak]
            selector,
            #[weak]
            search,
            move |_| {
                selector.popover.set_child(Some(&selector.menu));
                selector.find.set_text("");
                selector.restore_focus.take();
                selector.clear_menu();
                glib::idle_add_local_once(glib::clone!(
                    #[weak]
                    search,
                    move || {
                        if search.is_mapped() {
                            search.grab_focus_without_selecting();
                        }
                    }
                ));
            }
        ));
        selector
    }

    pub fn connect_menu(&self, read: impl Fn() + Clone + 'static) {
        let opened = read.clone();
        self.popover.connect_show(move |_| opened());
        self.find.connect_search_changed(move |_| read());
    }

    pub fn connect_select(self: &Rc<Self>, select: impl Fn(Choice) + 'static) {
        let select = Rc::new(select);
        self.action.connect_activate(glib::clone!(
            #[weak(rename_to = button)]
            self.button,
            #[strong]
            select,
            move |_, value| {
                if let Some(id) = value.and_then(glib::Variant::str) {
                    button.popdown();
                    select(Choice::Once(Some(id.to_owned())));
                }
            }
        ));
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
            selector.button.popdown();
            select(Choice::Remember(if remember.is_active() {
                PickerChangeFormatRequest::Remember { expected, format }
            } else {
                PickerChangeFormatRequest::Forget { expected }
            }));
        });
    }

    fn options(&self) -> Vec<gtk::CheckButton> {
        let mut options = Vec::new();
        let mut child = self.choices.first_child();
        while let Some(widget) = child {
            if let Some(option) = widget.downcast_ref::<gtk::CheckButton>() {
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

    pub fn dismiss(&self) -> bool {
        let Some(popover) = self.button.popover().filter(|popover| popover.is_visible()) else {
            return false;
        };
        popover.popdown();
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
        self.popover.is_visible() && self.popover.child().as_ref() == Some(self.menu.upcast_ref::<gtk::Widget>())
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
                    #[weak(rename_to = popover)]
                    self.popover,
                    #[strong]
                    use_once,
                    move |_| {
                        popover.popdown();
                        use_once(once.id.clone());
                    }
                ));
                buttons.append(&button);
            }
            if let Some(request) = option.make_default {
                let button = gtk::Button::with_label(&why.make_default_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = popover)]
                    self.popover,
                    #[strong]
                    make_default,
                    move |_| {
                        popover.popdown();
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
            .width_request(340)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .max_content_height(420)
            .propagate_natural_height(true)
            .build();
        self.popover.set_child(Some(&comparison));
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

    fn option(self: &Rc<Self>, id: &str, name: &str, preview: &Rc<impl Fn() + 'static>) -> gtk::CheckButton {
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            // One line per style, shortened in the middle so the edition and variant at the end stay
            // readable; the tooltip and accessible name carry the whole name, as on the Mac.
            .hexpand(true)
            .single_line_mode(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(40)
            .build();
        let option = gtk::CheckButton::builder()
            .child(&label)
            .tooltip_text(name)
            .css_classes(["ibis-menu-item"])
            .action_name("format.choice")
            .action_target(&id.to_variant())
            .build();
        option.update_property(&[gtk::accessible::Property::Label(name)]);
        self.track_choice(&option, id, preview);
        option
    }

    fn track_choice(self: &Rc<Self>, option: &gtk::CheckButton, id: &str, preview: &Rc<impl Fn() + 'static>) {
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

    pub fn show_preview(&self, generation: u64, request: &PickerFormatPreviewRequest, text: Option<&str>) {
        if self.preview_request().is_some_and(|(current, active)| {
            current == generation && active.revision == request.revision && active.id == request.id
        }) {
            self.preview.set_tooltip_text(text);
            if let Some(text) = text {
                self.preview.set_text(text);
            } else {
                self.preview
                    .set_text(&crate::word("picker-native-format-preview-unavailable"));
            }
        }
    }

    pub fn confirm(&self, state: &PickerState) -> bool {
        let (screen, revision) = (&state.screen, state.revision);
        let changed = self.revision.replace(revision) != revision;
        if changed {
            if self.popover.is_visible() && !self.showing_menu() {
                self.dismiss();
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
        self.button.set_label(&screen.format_name);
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
    fn format_menu_and_preview_ignore_stale_queries_revisions_and_closed_popovers() {
        use ibis_core::contract::picker::PickerFormatOption;

        let search = gtk::Entry::new();
        let selector = Selector::new(&search);
        let window = gtk::Window::builder().child(&selector.button).build();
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
        selector.button.popup();
        let (generation, request) = selector.menu_request().expect("an open menu");
        selector.revision.set(request.revision + 1);
        selector.show_menu(generation, &request, groups(), || {});
        assert!(selector.options().is_empty(), "an old revision replaced the choices");

        let (generation, request) = selector.menu_request().unwrap();
        selector.show_menu(generation, &request, groups(), || {});
        selector.options()[0].grab_focus();
        let (generation, preview) = selector.preview_request().expect("a focused format");
        assert_eq!(preview.id, "pandoc");
        selector.show_preview(generation, &preview, Some("[@invented]"));
        assert_eq!(selector.preview.text(), "[@invented]");
        let older = PickerFormatPreviewRequest {
            id: preview.id.clone(),
            revision: preview.revision - 1,
        };
        selector.show_preview(generation, &older, Some("old citation"));
        assert_eq!(selector.preview.text(), "[@invented]");

        selector.find.set_text("zzqxv");
        assert!(selector.options().is_empty(), "choices remained active while searching");
        selector.show_preview(generation, &preview, Some("late citation"));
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
        assert!(selector.options().is_empty(), "the closed popover accepted a reply");
        window.close();
    }
}
