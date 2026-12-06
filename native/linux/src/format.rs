use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormat, PickerFormatPreviewRequest, PickerState, PickerWhyFormat,
    PickerWhyFormatRequest,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What choosing in the format menu asks for.
pub enum Choice {
    /// This citation only; `None` goes back to the usual format.
    Once(Option<String>),
    /// From now on in the app the picker was summoned over, as on the Mac.
    Remember(PickerChangeFormatRequest),
}

pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
    popover: gtk::Popover,
    menu: gtk::Box,
    why: gtk::Button,
    forget: gtk::Button,
    usual: gtk::Button,
    for_one: gtk::Button,
    back: gtk::Button,
    heading: gtk::Label,
    choices: gtk::Box,
    preview: gtk::Label,
    highlighted: RefCell<Option<String>>,
    revision: Cell<u64>,
    /// The scope the engine last sent, the app's name in it, and whether the
    /// list now chooses for this paste only.
    scope: RefCell<Option<ibis_core::contract::picker::PickerFormatScope>>,
    owner: RefCell<Option<String>>,
    once: Cell<bool>,
    held: Cell<bool>,
    format: RefCell<Option<String>>,
    /// Each format's name, and whether it can only be used once.
    names: RefCell<std::collections::HashMap<String, (String, bool)>>,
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
        let choices = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let (_, line_height) = search.create_pango_layout(Some("Mg")).pixel_size();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&choices)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .max_content_height(12 * line_height)
            .build();
        let preview = gtk::Label::builder()
            .label(crate::word("picker-native-format-preview"))
            .xalign(0.0)
            .yalign(0.0)
            .wrap(true)
            .lines(3)
            .height_request(3 * line_height)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .width_chars(32)
            .max_width_chars(42)
            .css_classes(["dim-label"])
            .build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(10)
            .margin_end(10)
            .build();
        let why = gtk::Button::new();
        let flat = |button: &gtk::Button| {
            button.add_css_class("flat");
            button.add_css_class("ibis-menu-item");
            button.set_visible(false);
        };
        let forget = gtk::Button::new();
        let usual = gtk::Button::new();
        // A submenu, as GNOME popovers open one: a row with an arrow, and a
        // back row in the page it opens.
        let for_one = gtk::Button::builder()
            .child(
                &gtk::CenterBox::builder()
                    .start_widget(&gtk::Label::new(Some(&crate::word("picker-pick-heading-this-paste"))))
                    .end_widget(&gtk::Image::from_icon_name("go-next-symbolic"))
                    .build(),
            )
            .build();
        let back_row = gtk::Box::builder().spacing(6).build();
        back_row.append(&gtk::Image::from_icon_name("go-previous-symbolic"));
        back_row.append(&gtk::Label::new(Some(&crate::word("picker-pick-heading-this-paste"))));
        let back = gtk::Button::builder().child(&back_row).build();
        for button in [&forget, &usual, &for_one, &back] {
            flat(button);
        }
        for button in [&forget, &usual] {
            if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                label.set_xalign(0.0);
            }
        }
        let heading = gtk::Label::builder()
            .xalign(0.0)
            .visible(false)
            .accessible_role(gtk::AccessibleRole::Heading)
            .css_classes(["caption-heading", "dim-label", "ibis-menu-heading"])
            .build();
        content.append(&why);
        content.append(&preview);
        content.append(&forget);
        content.append(&usual);
        content.append(&for_one);
        content.append(&back);
        content.append(&heading);
        content.append(&scrolled);
        let popover = gtk::Popover::builder().child(&content).build();
        button.set_popover(Some(&popover));
        let selector = Rc::new(Self {
            button,
            action,
            popover,
            menu: content,
            why,
            forget,
            usual,
            for_one,
            back,
            heading,
            choices,
            preview,
            highlighted: RefCell::default(),
            revision: Cell::default(),
            scope: RefCell::default(),
            owner: RefCell::default(),
            once: Cell::default(),
            held: Cell::default(),
            format: RefCell::default(),
            names: RefCell::default(),
        });
        for (button, once) in [(&selector.for_one, true), (&selector.back, false)] {
            button.connect_clicked(glib::clone!(
                #[weak]
                selector,
                move |_| {
                    selector.once.set(once);
                    selector.show_mode();
                    let target = if once { &selector.back } else { &selector.for_one };
                    target.grab_focus();
                }
            ));
        }
        // Open on the current format, so the arrow keys start from it.
        selector.popover.connect_show(glib::clone!(
            #[weak]
            selector,
            move |_| {
                let mut child = selector.choices.first_child();
                while let Some(widget) = child {
                    if widget
                        .downcast_ref::<gtk::CheckButton>()
                        .is_some_and(|option| option.is_active())
                    {
                        widget.grab_focus();
                        break;
                    }
                    child = widget.next_sibling();
                }
            }
        ));
        selector.popover.connect_closed(glib::clone!(
            #[weak]
            selector,
            #[weak]
            search,
            move |_| {
                selector.popover.set_child(Some(&selector.menu));
                selector.once.set(false);
                selector.show_mode();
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
        let selector = Rc::downgrade(self);
        self.action.connect_activate(glib::clone!(
            #[strong]
            select,
            move |_, value| {
                let (Some(selector), Some(id)) = (selector.upgrade(), value.and_then(glib::Variant::str)) else {
                    return;
                };
                // A format that shares references is used once, as on the Mac.
                // Read the page before closing the menu turns it back.
                let once_only = selector.names.borrow().get(id).is_some_and(|(_, once)| *once);
                let remember = (selector.remembering() && !once_only)
                    .then(|| selector.scope.borrow().clone())
                    .flatten();
                selector.button.popdown();
                select(match remember {
                    Some(expected) => Choice::Remember(PickerChangeFormatRequest::Remember {
                        expected,
                        format: id.to_owned(),
                    }),
                    None => Choice::Once(Some(id.to_owned())),
                });
            }
        ));
        let selector = Rc::downgrade(self);
        self.forget.connect_clicked(glib::clone!(
            #[strong]
            select,
            move |_| {
                let Some(selector) = selector.upgrade() else { return };
                selector.button.popdown();
                if let Some(expected) = selector.scope.borrow().clone() {
                    select(Choice::Remember(PickerChangeFormatRequest::Forget { expected }));
                }
            }
        ));
        let button = self.button.downgrade();
        self.usual.connect_clicked(move |_| {
            if let Some(button) = button.upgrade() {
                button.popdown();
            }
            select(Choice::Once(None));
        });
    }

    /// Whether choosing remembers the format for the captured app.
    fn remembering(&self) -> bool {
        self.owner.borrow().is_some() && !self.once.get()
    }

    /// Show the page the menu is on: the app's formats, or this paste only.
    fn show_mode(&self) {
        let owner = self.owner.borrow();
        let once = self.once.get();
        let remembering = owner.is_some() && !once;
        self.why.set_visible(!once && self.why.is_sensitive());
        self.preview.set_visible(!once || owner.is_none());
        self.for_one.set_visible(remembering);
        self.back.set_visible(owner.is_some() && once);
        self.forget.set_visible(remembering && !self.forget.label().unwrap_or_default().is_empty());
        self.usual.set_visible(!once && !self.usual.label().unwrap_or_default().is_empty());
        let heading = owner
            .as_deref()
            .filter(|_| !once)
            .map(|owner| crate::word_with("picker-native-remember-format", &[("app", owner)]));
        self.heading.set_text(heading.as_deref().unwrap_or_default());
        self.heading.set_visible(heading.is_some());
        // The tick marks what this page would keep choosing.
        let current = if remembering {
            !self.held.get()
        } else {
            self.held.get() || owner.is_none()
        };
        let checked = self.format.borrow().clone().filter(|_| current).unwrap_or_default();
        self.action.set_state(&checked.to_variant());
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
        while let Some(child) = self.choices.first_child() {
            self.choices.remove(&child);
        }
        let preview = Rc::new(preview);
        self.names.replace(
            formats
                .iter()
                .map(|entry| (entry.id.clone(), (entry.name.clone(), entry.once_only)))
                .collect(),
        );
        let mut group = None;
        for entry in formats
            .iter()
            .filter(|entry| !entry.once_only)
            .chain(formats.iter().filter(|entry| entry.once_only))
        {
            if group != Some(entry.group.as_str()) {
                group = Some(entry.group.as_str());
                let label = gtk::Label::builder()
                    .label(&entry.group)
                    .xalign(0.0)
                    .accessible_role(gtk::AccessibleRole::Heading)
                    .css_classes(["caption-heading", "dim-label", "ibis-menu-heading"])
                    .build();
                self.choices.append(&label);
            }
            let option = gtk::CheckButton::with_label(&entry.name);
            option.add_css_class("ibis-menu-item");
            option.set_action_name(Some("format.choice"));
            option.set_action_target_value(Some(&entry.id.to_variant()));
            self.track_choice(&option, &entry.id, &preview);
            self.choices.append(&option);
        }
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
        self.preview.set_text(&crate::word("picker-native-format-preview"));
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
            self.why.set_label(&why.label);
            self.why.set_visible(why.enabled);
            self.why.set_sensitive(why.enabled);
        }
        // An app the picker can name keeps its own format, unless a project chose it.
        let owner = screen
            .format_owner
            .clone()
            .filter(|_| state.format_scope.as_ref().is_some_and(|scope| scope.project.is_none()));
        if *self.owner.borrow() != owner {
            self.once.set(false);
        }
        self.owner.replace(owner);
        self.scope.replace(state.format_scope.clone());
        self.held.set(state.format_held);
        self.format.replace(state.format.clone());
        let forget = screen
            .remembered_format_owner
            .as_deref()
            .map(|owner| crate::word_with("picker-native-forget-format", &[("app", owner)]));
        self.forget.set_label(forget.as_deref().unwrap_or_default());
        let usual = state
            .format_scope
            .as_ref()
            .filter(|_| state.format_held)
            .and_then(|scope| scope.format.as_deref())
            .and_then(|id| self.names.borrow().get(id).map(|(name, _)| name.clone()))
            .map(|name| crate::word_with("picker-native-use-usual", &[("format", &name)]));
        self.usual.set_label(usual.as_deref().unwrap_or_default());
        for button in [&self.forget, &self.usual] {
            if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                label.set_xalign(0.0);
            }
        }
        self.show_mode();
        self.button.set_label(&screen.format_name);
        self.button
            .set_sensitive(action(screen, PickerActionId::Format).is_some_and(|action| action.enabled));
        self.button.set_tooltip_text(screen.format_context.as_deref());
        self.button
            .update_property(&[gtk::accessible::Property::Label(&screen.format_accessibility_label)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn format_preview_ignores_an_old_revision_and_a_closed_menu() {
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
        selector.button.set_sensitive(true);
        window.present();
        selector.button.popup();
        let choice = selector.choices.last_child().unwrap();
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
        assert!(selector.dismiss());
        selector.show_preview(&request, Some("late citation"));
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview"));
        window.close();
    }
}
