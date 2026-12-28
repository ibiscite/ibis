//! Choosing, finding and starting a library.

use super::*;

impl Picker {
    /// The library open now, chosen in Settings or Welcome; else the file Ibis was opened with.
    pub(super) fn open_library(&self) -> Option<String> {
        (self.library_file.borrow().clone()).or_else(|| self.file.borrow().clone())
    }

    pub(super) fn choose_source(self: &Rc<Self>, path: String) {
        self.choose_library_source(settings::LibraryChoice::File(path));
    }

    pub(super) fn choose_library_source(self: &Rc<Self>, choice: settings::LibraryChoice) {
        if let settings::LibraryChoice::ZoteroWeb = choice {
            // Settings holds the key and the libraries; nothing changes until the person turns one on.
            if let Some(app) = gio::Application::default() {
                app.activate_action("settings", None);
            }
            if let Some(view) = self.settings.get() {
                view.open_detail(
                    ibis_engine::settings::declaration::PageId::Libraries,
                    ibis_core::contract::settings::SettingsDetailTarget::ZoteroWeb {},
                );
            }
            return;
        }
        if !self.closed.get() {
            self.leave_practice();
            self.choose_library.set_sensitive(false);
            self.enqueue(match choice {
                settings::LibraryChoice::File(path) => Input::Ask(Turn::ChooseLibrary(path)),
                settings::LibraryChoice::New(path) => Input::Ask(Turn::StartLibrary(path)),
                settings::LibraryChoice::Zotero => Input::Ask(Turn::ChooseZotero),
                settings::LibraryChoice::PreviousZotero => Input::Ask(Turn::RestoreNightly),
                settings::LibraryChoice::ZoteroWeb => return,
            });
        }
    }

    /// Where a library is being chosen: the Ibis window or Settings in front, otherwise the picker.
    fn chooser_window(&self) -> Option<gtk::Window> {
        let front = gio::Application::default()
            .and_downcast::<gtk::Application>()
            .and_then(|app| app.active_window())
            .filter(|window| window.is_active());
        if front.is_some() {
            return front;
        }
        match self
            .settings
            .get()
            .filter(|view| view.is_visible() && !self.search.is_mapped())
        {
            Some(view) => Some(view.window().clone().upcast()),
            None => self.search.root().and_downcast(),
        }
    }

    pub(super) fn show_library_problem(&self, text: &str) {
        if let Some(view) = self.welcome.get().filter(|view| view.is_visible()) {
            return view.reject_library(text);
        }
        if let Some(view) = self.settings.get().filter(|view| view.is_visible()) {
            return view.library.reject(text);
        }
        let picker = self.search.root().and_downcast::<gtk::Window>();
        if let Some(window) = self.chooser_window().filter(|window| Some(window) != picker.as_ref()) {
            let dialog = adw::AlertDialog::new(Some(&word("settings-library-unreadable")), Some(text));
            dialog.add_response("close", &word("onboarding-card-close"));
            dialog.present(Some(&window));
            return;
        }
        self.choose_library.set_sensitive(true);
        self.choose_library.grab_focus();
        self.set_status(text);
    }

    /// Choose a library file. Locating a missing one starts in its old folder.
    pub(super) fn open_chooser(self: &Rc<Self>, locate: bool) {
        if !locate {
            // Ask what is here now, then offer the engine's choices; the reply opens the sheet.
            self.offering_sources.set(true);
            self.enqueue(Input::Ask(Turn::Discover));
            return;
        }
        self.open_file_chooser(self.library_file.borrow().as_deref());
    }

    /// The engine's Choose Library sheet, over the picker or Settings.
    pub(super) fn offer_sources(self: &Rc<Self>, sheet: &ibis_core::contract::settings::SettingsLibrarySources) {
        use ibis_core::contract::settings::SettingsLibrarySourceId as Id;
        use settings::{LibraryChoice, LibraryWay};
        let Some(window) = self.chooser_window() else {
            return;
        };
        let new_file = sheet.new_file.clone();
        settings::offer_sources(
            &window,
            sheet,
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |way| match way {
                    LibraryWay::Folder => picker.ask_for_library(LibraryChoice::File, |window, answer| {
                        settings::choose_folder(window, answer)
                    }),
                    LibraryWay::Source(Id::File) => picker.open_file_chooser(None),
                    LibraryWay::Source(Id::NewFile) => picker.start_library(&new_file),
                    LibraryWay::Source(Id::Zotero) => picker.choose_library_source(LibraryChoice::Zotero),
                    LibraryWay::Source(Id::PreviousZotero) => {
                        picker.choose_library_source(LibraryChoice::PreviousZotero)
                    }
                    LibraryWay::Source(Id::ZoteroWeb) => picker.choose_library_source(LibraryChoice::ZoteroWeb),
                }
            ),
        );
    }

    pub(crate) fn accept_files(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        use ibis_core::contract::system_actions::{DropPlace, DroppedFiles};
        let (place, used) = (Rc::downgrade(self), Rc::downgrade(self));
        drops::accept(
            window,
            move || {
                let picker = place.upgrade()?;
                (!picker.practice.get() && !picker.editor_delivering.get())
                    .then(|| (DropPlace::Picker, picker.presentation.get()))
            },
            move |opening, answer| {
                // Escape while the engine reads the files leaves them alone, also
                // once the picker is open again.
                let Some(picker) =
                    (used.upgrade()).filter(|picker| picker.search.is_mapped() && picker.presentation.get() == opening)
                else {
                    return;
                };
                match answer {
                    Ok(DroppedFiles::OpenLibrary { path }) => picker.choose_source(path),
                    Ok(DroppedFiles::LookUpPdf { path }) => {
                        picker.enqueue(Input::Edit(PickerIntent::LookupPdf { path }));
                    }
                    Ok(DroppedFiles::OpenDocument { path }) => {
                        let _ = picker
                            .search
                            .activate_action("app.open-document", Some(&path.to_variant()));
                    }
                    Ok(DroppedFiles::Refused { text }) => picker.set_status(&text),
                    Ok(DroppedFiles::Import { .. }) | Err(_) => {
                        picker.set_status(&word("picker-native-request-failed"));
                    }
                }
            },
        );
    }

    pub(super) fn choose_manuscript(self: &Rc<Self>) {
        let Some(window) = self.chooser_window() else { return };
        let outside = Outside::new(self);
        let picker = Rc::downgrade(self);
        settings::choose_named_file(
            &window,
            "picker-choose-manuscript",
            &self.manuscript_extensions.borrow(),
            None,
            move |choice| {
                drop(outside);
                let Some(picker) = picker.upgrade().filter(|picker| !picker.closed.get()) else {
                    return;
                };
                match choice {
                    settings::FileChoice::Selected(path) => {
                        picker.enqueue(Input::Edit(PickerIntent::SuggestDocument { path }))
                    }
                    settings::FileChoice::Unavailable => picker.set_status(&word("picker-native-request-failed")),
                    settings::FileChoice::Dismissed => {}
                }
            },
        );
    }

    pub(super) fn open_file_chooser(self: &Rc<Self>, file: Option<&str>) {
        let folder = file
            .and_then(|file| std::path::Path::new(file).parent().map(gio::File::for_path))
            .filter(|folder| folder.query_exists(gio::Cancellable::NONE));
        self.ask_for_library(settings::LibraryChoice::File, |window, answer| {
            settings::choose_file(window, &self.library_extensions.borrow(), folder.as_ref(), answer)
        });
    }

    /// A new, empty `.bib` where the person says. The engine writes it and chooses it.
    pub(super) fn start_library(self: &Rc<Self>, name: &str) {
        self.ask_for_library(settings::LibraryChoice::New, |window, answer| {
            settings::start_file(window, name, answer)
        });
    }

    /// Opens a file dialog where a library is being chosen, and uses what was chosen in it.
    fn ask_for_library(
        self: &Rc<Self>,
        library: fn(String) -> settings::LibraryChoice,
        ask: impl FnOnce(&gtk::Window, Box<dyn FnOnce(settings::FileChoice)>),
    ) {
        let Some(window) = self.chooser_window() else {
            return;
        };
        let outside = Outside::new(self);
        let answer = glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |choice| {
                drop(outside);
                match choice {
                    settings::FileChoice::Selected(path) => picker.choose_library_source(library(path)),
                    settings::FileChoice::Unavailable => {
                        picker.show_library_problem(&word("picker-native-request-failed"))
                    }
                    settings::FileChoice::Dismissed => {
                        picker.choose_library.grab_focus();
                    }
                }
            }
        );
        ask(&window, Box::new(answer));
    }

    /// Open the library file in its own app, or Zotero when the library is Zotero's.
    pub(super) fn open_source(&self, file: Option<&str>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if let Some(file) = file {
            gtk::FileLauncher::new(Some(&gio::File::for_path(file))).launch(
                Some(&window),
                gio::Cancellable::NONE,
                |_| {},
            );
        } else if let Some(zotero) = gio::AppInfo::all().into_iter().find(|app| {
            app.id()
                .is_some_and(|id| ["zotero.desktop", "org.zotero.Zotero.desktop"].contains(&id.as_str()))
        }) {
            let context = gtk::prelude::WidgetExt::display(&window).app_launch_context();
            let _ = zotero.launch(&[], Some(&context));
        }
    }
}
