use adw::prelude::*;
use ibis_engine::catalogue;
use ibis_engine::settings::declaration::{self, Control, Platform, StepId};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct Welcome {
    window: adw::ApplicationWindow,
    step: Rc<Cell<usize>>,
    last: usize,
    shortcut: Rc<RefCell<Option<String>>>,
    render: Rc<dyn Fn()>,
    library: adw::ActionRow,
}

impl Welcome {
    pub fn new(app: &adw::Application, choose_library: impl Fn() + 'static, open_picker: impl Fn() + 'static) -> Self {
        let declaration = declaration::compile(Platform::Linux, catalogue::language()).expect("Welcome words");
        let words = declaration.words;
        let onboarding = declaration.onboarding;
        let last = onboarding.steps.len() - 1;
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(&words[onboarding.title])
            .default_width(560)
            .default_height(400)
            .hide_on_close(true)
            .build();
        let layout = gtk::Box::new(gtk::Orientation::Vertical, 16);
        layout.set_margin_start(24);
        layout.set_margin_end(24);
        layout.set_margin_top(24);
        layout.set_margin_bottom(24);
        let heading = gtk::Label::builder().css_classes(["title-1"]).build();
        let line = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build();
        let rows = adw::PreferencesGroup::builder().vexpand(true).build();
        let library = adw::ActionRow::builder().use_markup(false).build();
        let keys = adw::ActionRow::builder().use_markup(false).build();
        let open = adw::ActionRow::builder().use_markup(false).build();
        rows.add(&library);
        rows.add(&keys);
        rows.add(&open);
        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let progress = gtk::Label::builder().hexpand(true).xalign(0.0).build();
        let back = gtk::Button::with_label(&words[onboarding.back]);
        let next = gtk::Button::with_label(&words[onboarding.next]);
        next.add_css_class("suggested-action");
        footer.append(&progress);
        footer.append(&back);
        footer.append(&next);
        layout.append(&heading);
        layout.append(&line);
        layout.append(&rows);
        layout.append(&footer);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&layout));
        window.set_content(Some(&toolbar));

        let choose_library = Rc::new(choose_library);
        let open_picker = Rc::new(open_picker);
        for (id, row) in [
            (StepId::Library, &library),
            (StepId::Shortcut, &keys),
            (StepId::Try, &open),
        ] {
            if let Some(declared) = onboarding
                .steps
                .iter()
                .find(|step| step.id == id)
                .and_then(|step| step.rows.first())
            {
                row.set_title(&words[declared.label]);
                row.set_subtitle(&words[declared.help_line]);
                let label = match declared.control {
                    Control::Library => Some(crate::word("picker-native-choose-title")),
                    Control::Action { button } => Some(words[button].clone()),
                    _ => None,
                };
                if let Some(label) = label {
                    let button = gtk::Button::builder().label(label).valign(gtk::Align::Center).build();
                    row.add_suffix(&button);
                    row.set_activatable_widget(Some(&button));
                    if id == StepId::Library {
                        let choose_library = Rc::clone(&choose_library);
                        button.connect_clicked(move |_| choose_library());
                    } else {
                        let open_picker = Rc::clone(&open_picker);
                        button.connect_clicked(move |_| open_picker());
                    }
                }
            }
        }
        let step = Rc::new(Cell::new(0usize));
        let shortcut: Rc<RefCell<Option<String>>> = Rc::default();
        let render: Rc<dyn Fn()> = {
            let (step, shortcut, back, next, library) = (
                step.clone(),
                shortcut.clone(),
                back.clone(),
                next.clone(),
                library.clone(),
            );
            Rc::new(move || {
                let index = step.get();
                let current = &onboarding.steps[index];
                let shortcut = shortcut.borrow();
                heading.set_text(&words[current.title]);
                let instruction = if current.id == StepId::Try {
                    shortcut
                        .as_ref()
                        .map(|key| words["onboarding-try-shortcut"].replace("{IBIS_VALUE}", key))
                } else {
                    None
                };
                line.set_text(instruction.as_deref().unwrap_or(&words[current.line]));
                library.set_visible(current.id == StepId::Library);
                keys.set_visible(current.id == StepId::Shortcut);
                keys.set_subtitle(shortcut.as_deref().unwrap_or(&crate::word("shortcuts-not-assigned")));
                open.set_visible(current.id == StepId::Try && shortcut.is_none());
                progress.set_text(
                    &words[onboarding.progress]
                        .replace("{IBIS_VALUE}", &(index + 1).to_string())
                        .replace("{IBIS_COUNT}", &(last + 1).to_string()),
                );
                back.set_sensitive(index != 0);
                next.set_visible(index != last);
            })
        };
        for (button, offset) in [(back, -1), (next, 1)] {
            let (step, render) = (step.clone(), Rc::downgrade(&render));
            button.connect_clicked(move |_| {
                step.set(step.get().saturating_add_signed(offset).min(last));
                if let Some(render) = render.upgrade() {
                    render();
                }
            });
        }
        render();
        Self {
            window,
            step,
            last,
            shortcut,
            render,
            library,
        }
    }

    pub fn present(&self, shortcut: Option<&str>) {
        self.set_shortcut(shortcut);
        self.window.present();
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>) {
        self.shortcut.replace(shortcut.map(str::to_owned));
        (self.render)();
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && self.step.get() == self.last && self.shortcut.borrow().is_some()
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    pub fn library_status(&self, text: &str) {
        self.library.set_subtitle(text);
    }
}
