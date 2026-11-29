use adw::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;

use crate::engine::Format;
use ibis_engine::catalogue;

pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
    formats: RefCell<Vec<Format>>,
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
        Self {
            button,
            action,
            formats: RefCell::new(Vec::new()),
        }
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

    pub fn load(&self, formats: Vec<Format>, search: &gtk::Entry) {
        let choices = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(10)
            .margin_end(10)
            .build();
        for (styles, label) in [(false, "picker-key-formats"), (true, "picker-formatted-styles")] {
            let mut group = formats.iter().filter(|entry| entry.can_keep_order == styles).peekable();
            if group.peek().is_none() {
                continue;
            }
            let label = gtk::Label::builder()
                .label(crate::word(label))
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
        self.button.set_sensitive(!formats.is_empty());
        self.formats.replace(formats);
    }

    pub fn confirm(&self, id: Option<&str>) {
        self.action.set_state(&id.unwrap_or_default().to_variant());
        let formats = self.formats.borrow();
        let name = formats.iter().find(|entry| Some(entry.id.as_str()) == id);
        let name = name.map(|entry| entry.name.as_str());
        let default = crate::word("picker-native-format");
        let accessible = name
            .and_then(|name| catalogue::text("picker-native-format-value", None, &[("format", name)]))
            .unwrap_or_else(|| default.clone());
        self.button.set_label(name.unwrap_or(&default));
        self.button
            .update_property(&[gtk::accessible::Property::Label(&accessible)]);
    }
}
