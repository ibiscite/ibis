use super::*;

pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    try_picker: gtk::Button,
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(String) + 'static,
        open_picker: impl Fn() + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let text = |id| declaration.words[id].as_str();
        let window = adw::Window::builder()
            .title(text(onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .modal(true)
            .default_width(500)
            .build();
        window.set_application(parent.application().as_ref());
        let stack = gtk::Stack::builder().vexpand(true).build();
        let select = Rc::new(select);
        let open_picker = Rc::new(open_picker);
        let mut library = None;
        let mut shortcut = None;
        let mut try_picker = None;
        let steps: Vec<_> = onboarding
            .steps
            .iter()
            .map(|step| {
                let panel = gtk::Box::new(gtk::Orientation::Vertical, 12);
                let title = gtk::Label::builder()
                    .label(text(step.title))
                    .wrap(true)
                    .xalign(0.0)
                    .css_classes(["title-2"])
                    .build();
                let line = gtk::Label::builder()
                    .label(text(step.line))
                    .wrap(true)
                    .xalign(0.0)
                    .build();
                panel.append(&title);
                panel.append(&line);
                if !step.rows.is_empty() {
                    let group = adw::PreferencesGroup::new();
                    for row in &step.rows {
                        match (&row.control, &row.binding) {
                            (Control::Library, _) => {
                                let select = Rc::clone(&select);
                                let view = LibraryRow::new(row, &declaration.words, &window, move |path| select(path));
                                group.add(&view.row);
                                group.add(&view.problem);
                                library = Some(view);
                            }
                            (Control::Shortcut { .. }, _) => {
                                let view = action_row(row, &declaration.words);
                                group.add(&view);
                                shortcut = Some(view);
                            }
                            (
                                Control::Action { button },
                                Binding::Action {
                                    key: Action::OpenPicker,
                                },
                            ) => {
                                let row = action_row(row, &declaration.words);
                                let button = gtk::Button::builder()
                                    .label(text(*button))
                                    .valign(gtk::Align::Center)
                                    .sensitive(false)
                                    .build();
                                row.add_suffix(&button);
                                row.set_activatable_widget(Some(&button));
                                let open_picker = Rc::clone(&open_picker);
                                button.connect_clicked(glib::clone!(
                                    #[weak]
                                    window,
                                    move |_| {
                                        window.close();
                                        open_picker();
                                    }
                                ));
                                group.add(&row);
                                try_picker = Some(button);
                            }
                            _ => continue,
                        }
                    }
                    panel.append(&group);
                }
                stack.add_child(&panel);
                panel
            })
            .collect();

        let progress = gtk::Label::builder().hexpand(true).xalign(0.0).build();
        let back = gtk::Button::with_label(text(onboarding.back));
        let next = gtk::Button::builder().css_classes(["suggested-action"]).build();
        let current = Rc::new(Cell::new(0));
        let progress_text = text(onboarding.progress);
        let next_text = text(onboarding.next);
        let done_text = text(onboarding.done);
        let show_step = Rc::new(glib::clone!(
            #[weak]
            stack,
            #[weak]
            progress,
            #[weak]
            next,
            #[weak]
            back,
            #[to_owned]
            progress_text,
            #[to_owned]
            next_text,
            #[to_owned]
            done_text,
            #[strong]
            current,
            #[upgrade_or]
            false,
            move |step: usize| {
                let Some(panel) = steps.get(step) else {
                    return false;
                };
                current.set(step);
                stack.set_visible_child(panel);
                let message = progress_text
                    .replace("{IBIS_VALUE}", &(step + 1).to_string())
                    .replace("{IBIS_COUNT}", &steps.len().to_string());
                progress.set_text(&message);
                if progress.is_mapped() {
                    progress.announce(&message, gtk::AccessibleAnnouncementPriority::Medium);
                }
                back.set_sensitive(step != 0);
                next.set_label(if step + 1 == steps.len() {
                    &done_text
                } else {
                    &next_text
                });
                true
            }
        ));
        show_step(0);
        back.connect_clicked(glib::clone!(
            #[strong]
            show_step,
            #[strong]
            current,
            move |_| {
                show_step(current.get().saturating_sub(1));
            }
        ));
        next.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| {
                if !show_step(current.get() + 1) {
                    window.close();
                }
            }
        ));

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        footer.append(&progress);
        footer.append(&back);
        footer.append(&next);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        content.append(&stack);
        content.append(&footer);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        window.set_content(Some(&toolbar));

        Self {
            window,
            library: library.expect("the Linux Welcome declaration has a library"),
            shortcut: shortcut.expect("the Linux Welcome declaration has an opening shortcut"),
            try_picker: try_picker.expect("the Linux Welcome declaration opens the picker"),
        }
    }

    pub fn present(&self, shortcut: Option<&str>) {
        self.set_shortcut(shortcut);
        self.library.loading();
        self.window.present();
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn set_shortcut(&self, status: Option<&str>) {
        show_shortcut(&self.shortcut, status);
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.library.saved(state);
        self.try_picker
            .set_sensitive(state.libraries.iter().any(|library| !library.missing));
    }

    pub fn unavailable(&self) {
        self.library.unavailable();
        self.try_picker.set_sensitive(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::Language;
    use ibis_engine::settings::declaration::{self, Platform};

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn welcome_draws_and_navigates_the_declared_steps() {
        adw::init().unwrap();
        let declaration = declaration::compile(Platform::Linux, Language::English).unwrap();
        let parent = adw::ApplicationWindow::builder().build();
        let welcome = Welcome::new(
            &parent,
            &declaration,
            |_| panic!("opening Welcome saved a library"),
            || panic!("navigating Welcome opened the picker"),
        );
        let onboarding = &declaration.onboarding;
        let toolbar = welcome.window.content().and_downcast::<adw::ToolbarView>().unwrap();
        let content = toolbar.content().unwrap();
        let stack = content.first_child().and_downcast::<gtk::Stack>().unwrap();
        let footer = content.last_child().unwrap();
        let next = footer.last_child().and_downcast::<gtk::Button>().unwrap();
        let back = next.prev_sibling().and_downcast::<gtk::Button>().unwrap();
        let title = || {
            stack
                .visible_child()
                .unwrap()
                .first_child()
                .and_downcast::<gtk::Label>()
                .unwrap()
                .text()
        };
        assert!(!back.is_sensitive());
        for (index, step) in onboarding.steps.iter().enumerate() {
            assert_eq!(title().as_str(), declaration.words[step.title]);
            if index + 1 < onboarding.steps.len() {
                next.emit_clicked();
            }
        }
        assert_eq!(next.label().unwrap(), declaration.words[onboarding.done]);
        back.emit_clicked();
        assert_eq!(
            title().as_str(),
            declaration.words[onboarding.steps[onboarding.steps.len() - 2].title]
        );
    }
}
