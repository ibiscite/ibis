use super::*;

pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    stack: gtk::Stack,
    try_it: TryIt,
    paste: Option<Rc<PreferenceRow>>,
    paste_access: Option<PasteAccess>,
}

struct TryIt {
    panel: gtk::Box,
    line: gtk::Label,
    row: adw::ActionRow,
    open: gtk::Button,
    instruction: String,
    fallback: String,
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(LibraryChoice) + 'static,
        open_picker: impl Fn() + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        allow_paste: impl Fn(&gtk::Window) + 'static,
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
        let select_preference = Rc::new(select_preference);
        let allow_paste = Rc::new(allow_paste);
        let mut library = None;
        let mut shortcut = None;
        let mut try_it = None;
        let mut paste = None;
        let mut paste_access = None;
        let steps: Vec<_> = onboarding
            .steps
            .iter()
            .map(|step| {
                let panel = gtk::Box::new(gtk::Orientation::Vertical, 12);
                let title = gtk::Label::builder()
                    .label(text(step.title))
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["title-2"])
                    .build();
                let line = gtk::Label::builder()
                    .label(text(step.line))
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .css_classes(["dim-label"])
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
                            (Control::Toggle { .. }, Binding::Preference { key: Preference::Paste }) => {
                                let select = select_preference.clone();
                                let control = PreferenceRow::new(row, &declaration.words, select);
                                if let Some(control) = &control {
                                    group.add(&control.row);
                                }
                                paste = control;
                            }
                            (
                                Control::Status { .. },
                                Binding::Native {
                                    key: ibis_engine::settings::declaration::Native::PasteAccess,
                                },
                            ) => {
                                let access = PasteAccess::new(row, &declaration.words, &window, allow_paste.clone());
                                group.add(&access.row);
                                paste_access = Some(access);
                            }
                            (
                                Control::Action { button },
                                Binding::Action {
                                    key: Action::OpenPicker,
                                },
                            ) => {
                                let row = action_row(row, &declaration.words);
                                let label = text(*button);
                                let button = gtk::Button::builder()
                                    .label(label)
                                    .valign(gtk::Align::Center)
                                    .sensitive(false)
                                    .build();
                                row.add_suffix(&button);
                                row.set_activatable_widget(Some(&button));
                                button.reset_relation(gtk::AccessibleRelation::LabelledBy);
                                button.update_property(&[gtk::accessible::Property::Label(label)]);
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
                                try_it = Some(TryIt {
                                    panel: panel.clone(),
                                    line: line.clone(),
                                    row,
                                    open: button,
                                    instruction: text("onboarding-try-shortcut").to_owned(),
                                    fallback: text(step.line).to_owned(),
                                });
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
        let next = gtk::Button::builder()
            .label(text(onboarding.next))
            .css_classes(["suggested-action"])
            .build();
        // The last step ends with Done, as on the Mac and Windows.
        let done = gtk::Button::builder()
            .label(text(onboarding.done))
            .css_classes(["suggested-action"])
            .visible(false)
            .build();
        done.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| window.close()
        ));
        let current = Rc::new(Cell::new(0));
        let progress_text = text(onboarding.progress);
        let show_step = Rc::new(glib::clone!(
            #[weak]
            stack,
            #[weak]
            progress,
            #[weak]
            next,
            #[weak]
            back,
            #[weak]
            done,
            #[to_owned]
            progress_text,
            #[strong]
            current,
            move |step: usize| {
                let Some(panel) = steps.get(step) else {
                    return;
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
                back.set_visible(step != 0);
                next.set_visible(step + 1 < steps.len());
                done.set_visible(step + 1 == steps.len());
            }
        ));
        show_step(0);
        window.connect_show(glib::clone!(
            #[strong]
            show_step,
            move |_| show_step(0)
        ));
        back.connect_clicked(glib::clone!(
            #[strong]
            show_step,
            #[strong]
            current,
            move |_| {
                show_step(current.get().saturating_sub(1));
            }
        ));
        next.connect_clicked(move |_| show_step(current.get() + 1));

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        footer.append(&progress);
        footer.append(&back);
        footer.append(&next);
        footer.append(&done);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(24)
            .margin_top(16)
            .margin_bottom(16)
            .margin_start(16)
            .margin_end(16)
            .build();
        // The bird above every step, as on Mac and Windows.
        let mark = crate::icons::mark(52);
        content.append(&mark);
        content.append(&stack);
        content.append(&footer);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        window.set_content(Some(&toolbar));

        Self {
            window,
            paste,
            paste_access,
            library: library.expect("the Linux Welcome declaration has a library"),
            shortcut: shortcut.expect("the Linux Welcome declaration has an opening shortcut"),
            stack,
            try_it: try_it.expect("the Linux Welcome declaration opens the picker"),
        }
    }

    pub fn present(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        self.window.present();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible()
            && !self.try_it.row.get_visible()
            && self.stack.visible_child().as_ref() == Some(self.try_it.panel.upcast_ref())
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        if let Some(key) = shortcut {
            self.try_it
                .line
                .set_text(&self.try_it.instruction.replace("{IBIS_VALUE}", key));
        } else {
            self.try_it.line.set_text(&self.try_it.fallback);
        }
        self.try_it.row.set_visible(shortcut.is_none());
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.library.saved(state);
        self.try_it.open.set_sensitive(true);
        if let Some(paste) = &self.paste {
            paste.confirm(&state.preferences.value(Preference::Paste));
        }
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }

    pub fn unavailable(&self) {
        self.library.unavailable();
        self.try_it.open.set_sensitive(false);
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
            |_, _| panic!("navigating Welcome saved a preference"),
            |_| panic!("navigating Welcome asked for paste access"),
        );
        let onboarding = &declaration.onboarding;
        assert!(gtk::test_accessible_has_property(
            &welcome.library.choose,
            gtk::AccessibleProperty::Label
        ));
        assert!(!gtk::test_accessible_has_relation(
            &welcome.library.choose,
            gtk::AccessibleRelation::LabelledBy
        ));
        let toolbar = welcome.window.content().and_downcast::<adw::ToolbarView>().unwrap();
        let content = toolbar.content().unwrap();
        let stack = content
            .first_child()
            .unwrap()
            .next_sibling()
            .and_downcast::<gtk::Stack>()
            .unwrap();
        let footer = content.last_child().unwrap();
        let done = footer.last_child().and_downcast::<gtk::Button>().unwrap();
        let next = done.prev_sibling().and_downcast::<gtk::Button>().unwrap();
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
        assert!(!back.is_visible());
        for (index, step) in onboarding.steps.iter().enumerate() {
            assert_eq!(title().as_str(), declaration.words[step.title]);
            if index + 1 < onboarding.steps.len() {
                next.emit_clicked();
            }
        }
        assert!(!next.is_visible());
        assert!(done.get_visible());
        welcome.set_shortcut(Some("Ctrl+Alt+Space"), Some("Open Ibis (Ctrl+Alt+Space)"));
        assert_eq!(welcome.shortcut.title(), "Open Ibis");
        assert_eq!(welcome.shortcut.subtitle().as_deref(), Some("Ctrl+Alt+Space"));
        assert_eq!(welcome.try_it.line.text(), "Press Ctrl+Alt+Space in any app.");
        assert!(!welcome.try_it.row.get_visible());
        welcome.set_shortcut(
            None,
            Some("The shortcut is waiting for approval in your desktop’s window."),
        );
        assert!(welcome.try_it.row.get_visible());
        assert_eq!(
            welcome.shortcut.subtitle().as_deref(),
            Some("The shortcut is waiting for approval in your desktop’s window.")
        );
        assert_eq!(
            welcome.try_it.row.subtitle().as_deref(),
            Some("Opens the picker so you can try a search.")
        );
        back.emit_clicked();
        assert_eq!(
            title().as_str(),
            declaration.words[onboarding.steps[onboarding.steps.len() - 2].title]
        );
    }
}
