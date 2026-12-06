use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{PickerActionId, PickerFormat, PickerFormatPreviewRequest, PickerScreen};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
    popover: gtk::Popover,
    choices: gtk::Box,
    preview: gtk::Label,
    highlighted: RefCell<Option<String>>,
    revision: Cell<u64>,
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
        content.append(&preview);
        content.append(&scrolled);
        let popover = gtk::Popover::builder().child(&content).build();
        button.set_popover(Some(&popover));
        let selector = Rc::new(Self {
            button,
            action,
            popover,
            choices,
            preview,
            highlighted: RefCell::default(),
            revision: Cell::default(),
        });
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

    pub fn connect_select(&self, select: impl Fn(String) + 'static) {
        self.action.connect_activate(glib::clone!(
            #[weak(rename_to = button)]
            self.button,
            move |_, value| {
                if let Some(id) = value.and_then(glib::Variant::str) {
                    button.popdown();
                    select(id.to_owned());
                }
            }
        ));
    }

    pub fn dismiss(&self) -> bool {
        let Some(popover) = self.button.popover().filter(|popover| popover.is_visible()) else {
            return false;
        };
        popover.popdown();
        true
    }

    pub fn load(self: &Rc<Self>, formats: &[PickerFormat], preview: impl Fn() + 'static) {
        self.dismiss();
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
            .filter(|_| self.popover.is_visible())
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

    pub fn confirm(&self, id: Option<&str>, screen: &PickerScreen, revision: u64) {
        if self.revision.replace(revision) != revision {
            self.reset_preview();
        }
        self.action.set_state(&id.unwrap_or_default().to_variant());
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
