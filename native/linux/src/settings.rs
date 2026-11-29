use crate::engine::{OpenedLibrary, SettingsState, absolute_filename};
use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use ibis_engine::catalogue;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub struct Settings {
    window: adw::PreferencesWindow,
    shortcut: adw::ActionRow,
    library: adw::ActionRow,
    active_source: adw::ActionRow,
    choose: gtk::Button,
    problem: adw::ActionRow,
    files: Rc<RefCell<FileOptions>>,
}

#[derive(Default)]
struct FileOptions {
    extensions: Vec<String>,
    folder: Option<gio::File>,
}

impl Settings {
    pub fn new(parent: &adw::ApplicationWindow, select: impl Fn(String) + 'static) -> Self {
        let window = adw::PreferencesWindow::builder()
            .title(word("shortcuts-command-settings"))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .modal(true)
            .default_width(540)
            .default_height(420)
            .build();
        window.set_application(parent.application().as_ref());

        let general = adw::PreferencesPage::builder()
            .title(word("settings-general"))
            .icon_name("preferences-system-symbolic")
            .build();
        let opening = adw::PreferencesGroup::builder().title(word("shortcuts-open")).build();
        let shortcut = adw::ActionRow::builder()
            .title(word("shortcuts-action-open"))
            .use_markup(false)
            .build();
        opening.add(&shortcut);
        general.add(&opening);

        let delivery = adw::PreferencesGroup::builder()
            .title(word("picker-delivery-clipboard"))
            .build();
        let copy = adw::ActionRow::builder()
            .title(word("shortcuts-action-copy-only"))
            .subtitle(gtk::accelerator_get_label(gdk::Key::Return, gdk::ModifierType::empty()))
            .build();
        delivery.add(&copy);
        general.add(&delivery);
        window.add(&general);

        let library_page = adw::PreferencesPage::builder()
            .title(word("app-tray-library"))
            .icon_name("folder-documents-symbolic")
            .build();
        let source = adw::PreferencesGroup::new();
        let library = adw::ActionRow::builder()
            .title(word("picker-library-status"))
            .subtitle(word("library-checking"))
            .use_markup(false)
            .build();
        let choose = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .valign(gtk::Align::Center)
            .sensitive(false)
            .build();
        library.add_suffix(&choose);
        source.add(&library);
        let active_source = adw::ActionRow::builder().use_markup(false).visible(false).build();
        source.add(&active_source);

        let problem = adw::ActionRow::builder().use_markup(false).visible(false).build();
        source.add(&problem);
        library_page.add(&source);
        window.add(&library_page);

        let files = Rc::new(RefCell::new(FileOptions::default()));
        let select = Rc::new(select);
        choose.connect_clicked(glib::clone!(
            #[weak]
            window,
            #[weak]
            choose,
            #[weak]
            problem,
            #[strong]
            files,
            move |_| {
                problem.set_visible(false);
                let files = files.borrow();
                choose_file(
                    &window,
                    &files.extensions,
                    files.folder.as_ref(),
                    glib::clone!(
                        #[weak]
                        choose,
                        #[weak]
                        problem,
                        #[strong]
                        select,
                        move |choice| match choice {
                            FileChoice::Selected(path) => {
                                choose.set_sensitive(false);
                                select(path);
                            }
                            FileChoice::Dismissed => {
                                choose.grab_focus();
                            }
                            FileChoice::Unavailable => {
                                show_problem(&problem, "settings-choice-failed");
                                choose.grab_focus();
                            }
                        }
                    ),
                );
            }
        ));

        Self {
            window,
            shortcut,
            library,
            active_source,
            choose,
            problem,
            files,
        }
    }

    pub fn present(&self, shortcut: Option<&str>) {
        self.set_shortcut(shortcut);
        self.problem.set_visible(false);
        self.choose.set_sensitive(false);
        self.window.present();
    }

    pub fn connect_hidden(&self, hidden: impl Fn() + 'static) {
        self.window.connect_hide(move |_| hidden());
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn set_shortcut(&self, status: Option<&str>) {
        let value = status.map_or_else(|| word("shortcuts-refusal-unavailable"), str::to_owned);
        self.shortcut.set_subtitle(&value);
    }

    pub fn saved(&self, state: &SettingsState, active: Option<&OpenedLibrary>) {
        let name = match &state.library {
            Some(library) if library.missing => {
                catalogue::text("app-tray-file-missing", None, &[("name", &library.name)])
                    .unwrap_or_else(|| library.name.clone())
            }
            Some(library) => catalogue::text("session-saved", None, &[("name", &library.name)])
                .unwrap_or_else(|| library.name.clone()),
            None => word("library-none-chosen"),
        };
        let label = if state.library.as_ref().is_some_and(|library| library.missing) {
            "picker-find-source-unnamed"
        } else {
            "picker-choose-library-menu"
        };
        self.choose.set_label(&word(label));
        let file = state.library.as_ref().and_then(|library| library.file.as_deref());
        self.files.replace(FileOptions {
            extensions: state.library_extensions.clone(),
            folder: file.and_then(|path| Path::new(path).parent()).map(gio::File::for_path),
        });
        self.library.set_subtitle(&name);
        self.library.set_tooltip_text(file);
        let active = active.filter(|active| {
            active.condition == "ready"
                && state
                    .library
                    .as_ref()
                    .is_none_or(|saved| active.name != saved.name || active.file != saved.file)
        });
        if let Some(active) = active {
            let label = catalogue::text("picker-using-shorthand", None, &[("value", &active.name)])
                .unwrap_or_else(|| active.name.clone());
            self.active_source.set_title(&label);
        }
        self.active_source.set_visible(active.is_some());
        self.problem.set_visible(false);
        self.choose.set_sensitive(true);
    }

    pub fn reject(&self) {
        show_problem(&self.problem, "settings-choice-failed");
        self.choose.set_sensitive(true);
        self.choose.grab_focus();
    }

    pub fn unavailable(&self) {
        self.active_source.set_visible(false);
        show_problem(&self.problem, "settings-read-failed");
        self.choose.set_sensitive(false);
    }
}

fn show_problem(row: &adw::ActionRow, message: &str) {
    row.set_title(&word(message));
    row.set_visible(true);
}

pub enum FileChoice {
    Selected(String),
    Dismissed,
    Unavailable,
}

pub fn choose_file(
    parent: &impl IsA<gtk::Window>,
    extensions: &[String],
    folder: Option<&gio::File>,
    selected: impl FnOnce(FileChoice) + 'static,
) {
    let dialog = gtk::FileDialog::builder()
        .title(word("picker-open-library"))
        .modal(true)
        .build();
    dialog.set_initial_folder(folder);
    if !extensions.is_empty() {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&word("app-tray-library")));
        for extension in extensions {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
    }
    dialog.open(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(match file {
            Ok(file) => file
                .path()
                .and_then(|path| absolute_filename(path.as_os_str()).ok())
                .map_or(FileChoice::Unavailable, FileChoice::Selected),
            Err(error) if error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled) => {
                FileChoice::Dismissed
            }
            Err(_) => FileChoice::Unavailable,
        });
    });
}
