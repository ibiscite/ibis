//! Native handoffs from a pressed card. The job keeps its turn until the chooser returns.
use super::*;
use ibis_core::contract::home::{CardDelivery, HomeShareFile, HomeShareHandoff};

fn failed() -> String {
    word("picker-native-request-failed")
}

fn chosen<T>(result: Result<T, glib::Error>) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if crate::dismissed(&error) || error.matches(gtk::DialogError::Cancelled) => Ok(None),
        Err(_) => Err(failed()),
    }
}

impl Home {
    pub(in crate::ibis_window) async fn deliver(
        self: &Rc<Self>,
        action: CardDelivery,
        title: &str,
        payload: HomeShareHandoff,
    ) {
        let Some(sheet) = self
            .library
            .card
            .borrow()
            .clone()
            .filter(|s| s.sharing && s.pressed.get())
        else {
            return;
        };
        let result = self.handoff(&sheet, action, title, payload).await;
        if !self.sharing() || !sheet.dialog.is_mapped() {
            return;
        }
        match result {
            Ok(true) => return self.dismiss_card(),
            Ok(false) => (),
            Err(message) if !sheet.connected() => return self.share_report(&message, None),
            Err(message) => sheet_problem(&sheet.error, &message),
        }
        sheet.list.set_sensitive(true);
        sheet.dialog.set_can_close(true);
        if let Some(focus) = sheet.return_focus.take() {
            focus.grab_focus();
        }
    }

    async fn handoff(
        self: &Rc<Self>,
        sheet: &Sheet,
        action: CardDelivery,
        title: &str,
        payload: HomeShareHandoff,
    ) -> Result<bool, String> {
        use CardDelivery::*;
        let parent = Some(&self.window);
        let library = self.library_file.borrow().clone();
        let check = async |file: &HomeShareFile, destination: Option<String>, replace| {
            let library = library.clone();
            let path = file.path.clone();
            let _turn = self.wait_turn().await.map_err(|_| failed())?;
            if !sheet.connected() || !sheet.dialog.is_mapped() || !self.sharing() {
                return Err(failed());
            }
            match self
                .ask(move |stream| stream.home_save_share(library, path, destination, replace))
                .await
            {
                Ok(None) if sheet.dialog.is_mapped() && self.sharing() => Ok(()),
                Ok(None) => Err(failed()),
                Ok(Some(message)) => Err(message),
                Err(error) => Err(problem(&error)),
            }
        };
        match action {
            Copy => {
                let content = crate::citation_content(
                    payload.text.as_deref().ok_or_else(failed)?,
                    payload.html.as_deref(),
                    payload.rtf.as_deref(),
                );
                self.window
                    .clipboard()
                    .set_content(Some(&content))
                    .map_err(|_| failed())?;
                self.say(&word("picker-copied"), None);
            }
            Save | SaveFolder => {
                let files = &payload.files;
                let file = if let [one] = files.as_slice() {
                    one
                } else {
                    let dialog = adw::AlertDialog::new(Some(&word("preview-save-as")), Some(title));
                    dialog.add_response("cancel", &word("home-cancel"));
                    for (i, file) in files.iter().enumerate() {
                        dialog.add_response(&i.to_string(), &file.label);
                    }
                    let Ok(i) = dialog.choose_future(parent).await.parse::<usize>() else {
                        return Ok(false);
                    };
                    &files[i]
                };
                let dialog = gtk::FileDialog::builder()
                    .title(word("preview-save-as"))
                    .modal(true)
                    .initial_name(&file.filename)
                    .build();
                let folder = action == SaveFolder;
                let target = if folder {
                    dialog.select_folder_future(parent)
                } else {
                    dialog.save_future(parent)
                };
                let Some(target) = chosen(target.await)? else {
                    return Ok(false);
                };
                let target = if folder { target.child(&file.filename) } else { target };
                let path = crate::local_path(target).ok_or_else(failed)?;
                // GTK returns a path, not whether it asked about replacement. A file
                // could also have appeared between the chooser and this callback.
                let replace = !folder && std::path::Path::new(&path).exists();
                if replace {
                    let label = word("settings-kept-bib-replace");
                    let ask = adw::AlertDialog::new(Some(&label), Some(&path));
                    ask.add_response("cancel", &word("home-cancel"));
                    ask.add_response("replace", &label);
                    ask.set_response_appearance("replace", adw::ResponseAppearance::Destructive);
                    if ask.choose_future(parent).await != "replace" {
                        return Ok(false);
                    }
                }
                check(file, Some(path.clone()), replace).await?;
                let name = file_name(&path).to_owned();
                let reveal: Run = Box::new(move |home| home.reveal(&path));
                self.say(
                    &name,
                    Some((&self.words(|w| w.reveal_file.clone()).unwrap_or_default(), reveal)),
                );
            }
            ShareText | ShareFiles | ShareFolder => {
                // The desktop OpenURI portal takes a file, including for formatted text.
                for file in &payload.files {
                    check(file, None, false).await?;
                }
                let file = payload.files.first().ok_or_else(failed)?;
                let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path)));
                launcher.set_always_ask(true);
                return Ok(chosen(launcher.launch_future(parent).await)?.is_some());
            }
        }
        Ok(true)
    }
}
