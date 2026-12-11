use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormat, PickerFormatChoices, PickerFormatPreviewRequest,
    PickerFormatScope, PickerState, PickerWhyFormat, PickerWhyFormatRequest,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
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
    quick: gtk::Box,
    choices: gtk::Box,
    no_matches: gtk::Label,
    /// Each format's name, and whether it can only be used once.
    names: RefCell<HashMap<String, (String, bool)>>,
    ranked: RefCell<Option<PickerFormatChoices>>,
    preview: gtk::Label,
    highlighted: RefCell<Option<String>>,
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
        let quick = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let choices = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.append(&quick);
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
            quick,
            choices,
            no_matches,
            names: RefCell::default(),
            ranked: RefCell::default(),
            preview,
            highlighted: RefCell::default(),
            revision: Cell::default(),
            scope: RefCell::default(),
            format: RefCell::default(),
            line_height,
        });
        selector.find.connect_search_changed(glib::clone!(
            #[weak]
            selector,
            move |_| selector.filter()
        ));
        // Return picks the first format the search leaves; Down moves into the list.
        selector.find.connect_activate(glib::clone!(
            #[weak]
            selector,
            move |_| {
                if let Some(option) = selector.visible_options().first() {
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
                    && let Some(option) = selector.visible_options().first()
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
                let current = selector
                    .options()
                    .into_iter()
                    .find(|option| option.is_active());
                match current {
                    Some(option) => option.grab_focus(),
                    None => selector.find.grab_focus(),
                };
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
                selector.highlighted.take();
                selector.reset_preview();
                glib::idle_add_local_once(glib::clone!(
                    #[weak]
                    search,
                    move || {
                        if search.is_mapped() {
                            search.grab_focus();
                        }
                    }
                ));
            }
        ));
        selector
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

    fn options_in(container: &gtk::Box) -> Vec<gtk::CheckButton> {
        let mut options = Vec::new();
        let mut child = container.first_child();
        while let Some(widget) = child {
            if let Some(option) = widget.downcast_ref::<gtk::CheckButton>() {
                options.push(option.clone());
            }
            child = widget.next_sibling();
        }
        options
    }

    fn options(&self) -> Vec<gtk::CheckButton> {
        let mut options = Self::options_in(&self.quick);
        options.extend(Self::options_in(&self.choices));
        options
    }

    fn visible_options(&self) -> Vec<gtk::CheckButton> {
        self.options().into_iter().filter(|option| option.is_visible() && option.parent().is_some_and(|parent| parent.is_visible())).collect()
    }

    /// Show the formats whose names hold the search; a heading shows while one of its formats does.
    fn filter(&self) {
        let text = self.find.text().to_lowercase();
        let searching = !text.trim().is_empty();
        self.quick.set_visible(!searching);
        let mut heading: Option<gtk::Widget> = None;
        let mut shown = false;
        let mut child = self.choices.first_child();
        while let Some(widget) = child {
            if let Some(option) = widget.downcast_ref::<gtk::CheckButton>() {
                let matches = !searching
                    || option
                        .label()
                        .is_some_and(|label| label.to_lowercase().contains(text.trim()));
                option.set_visible(matches);
                shown |= matches;
            } else {
                if let Some(previous) = heading.replace(widget.clone()) {
                    previous.set_visible(shown);
                }
                shown = false;
            }
            child = widget.next_sibling();
        }
        if let Some(previous) = heading {
            previous.set_visible(shown);
        }
        let visible = self.visible_options();
        let no_matches = searching && visible.is_empty();
        let empty_changed = self.no_matches.is_visible() != no_matches;
        self.no_matches.set_visible(no_matches);
        let lost_highlight = self.highlighted.borrow().as_ref().is_some_and(|id| {
            !visible.iter().any(|option| {
                option.action_target_value().as_ref().and_then(glib::Variant::str) == Some(id.as_str())
            })
        });
        if lost_highlight {
            self.highlighted.take();
        }
        if empty_changed || lost_highlight {
            self.reset_preview();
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


    pub fn load(self: &Rc<Self>, formats: &[PickerFormat], preview: impl Fn() + 'static) {
        self.dismiss();
        self.names.replace(
            formats
                .iter()
                .map(|entry| (entry.id.clone(), (entry.name.clone(), entry.once_only)))
                .collect(),
        );
        // The ranked choices name formats from this list, so they are drawn again.
        let ranked = self.ranked.take();
        while let Some(child) = self.choices.first_child() {
            self.choices.remove(&child);
        }
        let preview = Rc::new(preview);
        let mut group = None;
        for entry in formats
            .iter()
            .filter(|entry| !entry.once_only)
            .chain(formats.iter().filter(|entry| entry.once_only))
        {
            if group != Some(entry.group.as_str()) {
                group = Some(entry.group.as_str());
                self.choices.append(&heading(&entry.group));
            }
            self.choices.append(&self.option(&entry.id, &entry.name, &preview));
        }
        let preview = Rc::clone(&preview);
        self.show_ranked(ranked.as_ref(), move || preview());
    }

    /// The engine's suggested and recent formats, above the whole list.
    pub fn show_ranked(self: &Rc<Self>, ranked: Option<&PickerFormatChoices>, preview: impl Fn() + 'static) {
        if self.ranked.borrow().as_ref() == ranked && self.quick.first_child().is_some() {
            return;
        }
        self.ranked.replace(ranked.cloned());
        while let Some(child) = self.quick.first_child() {
            self.quick.remove(&child);
        }
        let Some(ranked) = ranked else { return };
        let preview = Rc::new(preview);
        let names = self.names.borrow();
        for (label, ids) in [
            (&ranked.suggested_label, ranked.suggested.as_slice()),
            (&ranked.recent_label, ranked.recent.as_slice()),
            (&ranked.pinned_label, ranked.pinned.as_slice()),
        ] {
            let known: Vec<_> = ids
                .iter()
                .filter(|id| label != &ranked.pinned_label || Some(*id) != ranked.suggested.as_ref())
                .filter_map(|id| names.get(id).map(|(name, _)| (id, name)))
                .collect();
            if !known.is_empty() {
                self.quick.append(&heading(label));
                for (id, name) in known {
                    self.quick.append(&self.option(id, name, &preview));
                }
            }
        }
        if self.quick.first_child().is_some() {
            self.quick.append(&heading(&ranked.more_label));
        }
    }

    fn option(self: &Rc<Self>, id: &str, name: &str, preview: &Rc<impl Fn() + 'static>) -> gtk::CheckButton {
        let option = gtk::CheckButton::with_label(name);
        option.add_css_class("ibis-menu-item");
        option.set_action_name(Some("format.choice"));
        option.set_action_target_value(Some(&id.to_variant()));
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

    pub fn preview_request(&self) -> Option<PickerFormatPreviewRequest> {
        self.highlighted
            .borrow()
            .as_ref()
            .filter(|_| self.showing_menu())
            .map(|id| PickerFormatPreviewRequest {
                id: id.clone(),
                revision: self.revision.get(),
            })
    }

    pub fn show_preview(&self, request: &PickerFormatPreviewRequest, text: Option<&str>) {
        if self
            .preview_request()
            .is_some_and(|active| active.revision == request.revision && active.id == request.id)
        {
            self.preview.set_tooltip_text(text);
            if let Some(text) = text {
                self.preview.set_text(text);
            } else {
                self.preview
                    .set_text(&crate::word("picker-native-format-preview-unavailable"));
            }
        }
    }


    pub fn confirm(&self, state: &PickerState) {
        let (screen, revision) = (&state.screen, state.revision);
        if self.revision.replace(revision) != revision {
            if self.popover.is_visible() && !self.showing_menu() {
                self.dismiss();
            }
            self.reset_preview();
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
            .is_none_or(|id| self.names.borrow().get(id).is_none_or(|(_, once)| *once));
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
    fn format_preview_ignores_an_old_revision_a_hidden_choice_and_a_closed_menu() {
        let search = gtk::Entry::new();
        let selector = Selector::new(&search);
        let window = gtk::Window::builder().child(&selector.button).build();
        selector.load(
            &[PickerFormat {
                id: "pandoc".to_owned(),
                name: "Pandoc".to_owned(),
                forms: Vec::new(),
                group: "Citation keys".to_owned(),
                once_only: false,
            }],
            || {},
        );
        selector.show_ranked(
            Some(&PickerFormatChoices {
                suggested: Some("pandoc".to_owned()),
                pinned: Vec::new(),
                pinned_label: "Pinned".to_owned(),
                recent: Vec::new(),
                suggested_label: "Suggested format".to_owned(),
                recent_label: "Recent".to_owned(),
                more_label: "More".to_owned(),
            }),
            || {},
        );
        selector.button.set_sensitive(true);
        window.present();
        selector.button.popup();
        let choice = selector.quick.first_child().and_then(|heading| heading.next_sibling()).unwrap();
        choice.grab_focus();
        let request = selector.preview_request().expect("a focused format");
        assert_eq!(request.id, "pandoc");
        selector.show_preview(&request, Some("[@invented]"));
        assert_eq!(selector.preview.text(), "[@invented]");
        let older = PickerFormatPreviewRequest {
            id: request.id.clone(),
            revision: request.revision.wrapping_sub(1),
        };
        selector.show_preview(&older, Some("old citation"));
        assert_eq!(selector.preview.text(), "[@invented]");
        selector.find.set_text("zzqxv");
        selector.filter();
        assert!(selector.no_matches.is_visible());
        assert!(selector.preview_request().is_none());
        selector.show_preview(&request, Some("late citation"));
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview-unavailable"));
        selector.find.set_text("");
        selector.filter();
        assert!(!selector.no_matches.is_visible());
        assert!(selector.dismiss());
        selector.show_preview(&request, Some("late citation"));
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview"));
        window.close();
    }
}
