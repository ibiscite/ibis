use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormat, PickerScreen, PickerWhyFormat,
};

pub struct Selector {
    pub button: gtk::MenuButton,
    action: gio::SimpleAction,
    why: gtk::Button,
    menu: gtk::ScrolledWindow,
    popover: gtk::Popover,
}

impl Selector {
    pub fn new(search: &gtk::Entry) -> Self {
        let button = gtk::MenuButton::builder()
            .label(crate::word("picker-native-format"))
            .sensitive(false)
            .build();
        let action = gio::SimpleAction::new_stateful("choice", Some(glib::VariantTy::STRING), &"".to_variant());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        button.insert_action_group("format", Some(&actions));
        let why = gtk::Button::builder().sensitive(false).build();
        let menu = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .propagate_natural_height(true)
            .build();
        let popover = gtk::Popover::builder().child(&menu).build();
        popover.connect_closed(glib::clone!(
            #[weak]
            search,
            #[weak]
            menu,
            move |popover| {
                popover.set_child(Some(&menu));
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
        button.set_popover(Some(&popover));
        Self {
            button,
            action,
            why,
            menu,
            popover,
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

    pub fn connect_why(&self, explain: impl Fn() + 'static) {
        self.why.connect_clicked(move |_| explain());
    }

    pub fn load(&self, formats: &[PickerFormat], search: &gtk::Entry) {
        let choices = popover_content();
        self.menu.set_child(None::<&gtk::Widget>);
        if let Some(parent) = self.why.parent().and_downcast::<gtk::Box>() {
            parent.remove(&self.why);
        }
        choices.append(&self.why);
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
        self.menu.set_max_content_height(12 * line_height);
        self.menu.set_child(Some(&choices));
    }

    pub fn show_why(
        &self,
        why: PickerWhyFormat,
        use_once: impl Fn(Option<String>) + Clone + 'static,
        make_default: impl Fn(PickerChangeFormatRequest) + Clone + 'static,
    ) {
        if !self.popover.is_visible() {
            return;
        }
        let content = popover_content();
        let title = explanation_label(&why.title);
        title.add_css_class("heading");
        content.append(&title);
        content.append(&explanation_label(&why.reason));
        for option in why.options {
            content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            let label = explanation_label(&option.label);
            label.add_css_class("dim-label");
            content.append(&label);
            let name = explanation_label(&option.name);
            name.add_css_class("heading");
            content.append(&name);
            if let Some(text) = option.text {
                let text = explanation_label(&text);
                text.set_selectable(true);
                content.append(&text);
            }
            let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            if !option.current {
                let button = gtk::Button::with_label(&why.use_once_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = popover)]
                    self.popover,
                    #[strong]
                    use_once,
                    move |_| {
                        popover.popdown();
                        use_once(option.use_once.clone());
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
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(360)
            .propagate_natural_height(true)
            .max_content_height(360)
            .build();
        self.popover.set_child(Some(&scrolled));
    }

    pub fn confirm(&self, id: Option<&str>, screen: &PickerScreen) {
        self.action.set_state(&id.unwrap_or_default().to_variant());
        self.button.set_label(&screen.format_name);
        self.button
            .set_sensitive(action(screen, PickerActionId::Format).is_some_and(|action| action.enabled));
        self.button.set_tooltip_text(screen.format_context.as_deref());
        self.button
            .update_property(&[gtk::accessible::Property::Label(&screen.format_accessibility_label)]);
        if let Some(why) = action(screen, PickerActionId::WhyFormat) {
            self.why.set_label(&why.label);
            self.why.set_sensitive(why.enabled);
        }
    }
}

fn popover_content() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(10)
        .margin_end(10)
        .build()
}

fn explanation_label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build()
}
