use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{PickerActionId, PickerFormat, PickerScreen};

pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
}

impl Selector {
    pub fn new() -> Self {
        let button = gtk::MenuButton::builder()
            .label(crate::word("picker-native-format"))
            .sensitive(false)
            .build();
        let action = gio::SimpleAction::new_stateful("choice", Some(glib::VariantTy::STRING), &"".to_variant());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        button.insert_action_group("format", Some(&actions));
        Self { button, action }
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

    pub fn load(&self, formats: &[PickerFormat], search: &gtk::Entry) {
        let choices = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(10)
            .margin_end(10)
            .build();
        for group in formats.chunk_by(|left, right| left.group == right.group) {
            let label = gtk::Label::builder()
                .label(group[0].group.as_str())
                .xalign(0.0)
                .css_classes(["heading"])
                .build();
            choices.append(&label);
            for entry in group {
                let option = gtk::CheckButton::with_label(&entry.name);
                option.set_action_name(Some("format.choice"));
                option.set_action_target_value(Some(&entry.id.to_variant()));
                choices.append(&option);
            }
        }
        let (_, line_height) = search.create_pango_layout(Some("Mg")).pixel_size();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&choices)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .max_content_height(12 * line_height)
            .build();
        let popover = gtk::Popover::builder().child(&scrolled).build();
        popover.connect_closed(glib::clone!(
            #[weak]
            search,
            move |_| {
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
        self.button.set_popover(Some(&popover));
    }

    pub fn confirm(&self, id: Option<&str>, screen: &PickerScreen) {
        self.action.set_state(&id.unwrap_or_default().to_variant());
        self.button.set_label(&screen.format_name);
        self.button
            .set_sensitive(action(screen, PickerActionId::Format).is_some_and(|action| action.enabled));
        self.button.set_tooltip_text(screen.format_context.as_deref());
        self.button
            .update_property(&[gtk::accessible::Property::Label(&screen.format_accessibility_label)]);
    }
}
