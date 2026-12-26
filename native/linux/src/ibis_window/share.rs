use super::*;
use ibis_core::contract::home::HomePack;

impl Home {
    pub(super) fn show_pending_share(self: &Rc<Self>) {
        if !self.busy.get()
            && self.model.borrow().is_some()
            && let Some(source) = self.pending_share.take()
        {
            self.share_options(source, None);
        }
    }

    pub(super) fn share_options(self: &Rc<Self>, source: HomePackSource, current_style: Option<HomeSection>) {
        let options = self.model.borrow().as_ref().map(|model| model.pack_defaults.clone());
        if let Some(mut options) = options {
            options.style = current_style
                .and_then(|section| self.styles.borrow()[slot(section)].clone())
                .or(options.style);
            self.pack_dialog_for(source, options, None);
        }
    }

    pub(super) fn resume_share(self: &Rc<Self>, source: HomePackSource, options: HomePackOptions, status: &str) {
        self.busy.set(false);
        self.job.take();
        self.render();
        if self.pending_share.borrow().is_some() {
            self.show_pending_share();
        } else {
            self.pack_dialog_for(source, options, Some(status));
        }
    }

    fn pack_dialog_for(self: &Rc<Self>, source: HomePackSource, options: HomePackOptions, status: Option<&str>) {
        if self.busy.get() {
            return;
        }
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let words = &model.words;
        let (dialog, content) = pack_dialog(&words.share_pack);
        let rows = adw::PreferencesGroup::new();
        let name = match &source {
            HomePackSource::Selection { items } | HomePackSource::Draft { items } if items.is_empty() => return,
            HomePackSource::CheckedDocument { path } | HomePackSource::Document { path } => PathBuf::from(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            HomePackSource::Selection { items } => format!("{} ({})", words.chosen_references, items.len()),
            HomePackSource::Shown { .. } => return,
            HomePackSource::Draft { .. } => words.current_draft.clone(),
        };
        content.append(&label(&name));
        let names: Vec<_> = std::iter::once(words.default_style.as_str())
            .chain(model.styles.iter().map(|style| style.label.as_str()))
            .collect();
        let ids: Vec<_> = std::iter::once(None)
            .chain(model.styles.iter().map(|style| Some(style.id.clone())))
            .collect();
        let style = adw::ComboRow::builder()
            .title(&words.citation_style)
            .model(&gtk::StringList::new(&names))
            .selected(ids.iter().position(|id| id == &options.style).unwrap_or_default() as u32)
            .enable_search(true)
            .build();
        rows.add(&style);
        let format = adw::ComboRow::builder()
            .title(&words.pack_format)
            .model(&gtk::StringList::new(&[&words.pack_zip, &words.pack_folder]))
            .selected(u32::from(options.folder))
            .build();
        rows.add(&format);
        let pdfs = pack_toggle(&rows, &words.include_pdfs, options.pdfs);
        let files = pack_toggle(&rows, &words.include_reference_files, options.reference_files);
        let numbered = pack_toggle(&rows, &words.pack_numbered, options.numbered);
        content.append(&rows);
        if let Some(status) = status {
            content.append(&label(status));
        }
        let prepare = button(&words.review_pack, true);
        let close = dialog.downgrade();
        self.on_click(&prepare, move |home| {
            if home.busy.get() {
                return;
            }
            let options = HomePackOptions {
                folder: format.selected() == 1,
                numbered: numbered.is_active(),
                pdfs: pdfs.is_active(),
                reference_files: files.is_active(),
                style: ids.get(style.selected() as usize).cloned().flatten(),
            };
            if let Some(dialog) = close.upgrade() {
                dialog.close();
            }
            home.run(HomeWork::Share {
                source: source.clone(),
                options,
            });
        });
        content.append(&prepare);
        dialog.present(Some(&self.window));
    }

    pub(super) fn review_pack(self: &Rc<Self>, pack: HomePack, origin: HomePackSource, options: HomePackOptions) {
        let model = self.model.borrow();
        let Some(model) = model.as_ref() else { return };
        let words = &model.words;
        let (dialog, content) = pack_dialog(&words.share_pack);
        content.append(&label(&pack.filename));
        content.append(&label(&pack.summary));
        for list in [&pack.titles, &pack.files, &pack.exclusions] {
            if !list.is_empty() {
                content.append(&label(&list.join("\n")));
            }
        }
        if let Some(revision) = pack.acknowledge {
            let proceed = button(&words.continue_without_files, true);
            let close = dialog.downgrade();
            let edit = (origin.clone(), options.clone());
            self.on_click(&proceed, move |home| {
                if let Some(dialog) = close.upgrade() {
                    dialog.close();
                }
                home.pack_edit.replace(Some(edit.clone()));
                home.run(HomeWork::AcknowledgePack { revision });
            });
            content.append(&proceed);
        }
        let edit = button(&words.edit_pack, false);
        let close = dialog.downgrade();
        self.on_click(&edit, move |home| {
            if let Some(dialog) = close.upgrade() {
                dialog.close();
            }
            home.pack_dialog_for(origin.clone(), options.clone(), None);
        });
        content.append(&edit);
        let Some(pack) = pack.handoff else {
            dialog.present(Some(&self.window));
            return;
        };
        let error = label("");
        error.add_css_class("error");
        error.set_visible(false);
        content.append(&error);
        let line = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        let save = button(&words.save_pack, true);
        let source = pack.path.clone();
        let filename = pack.filename;
        let save_error = error.clone();
        self.on_click(&save, move |home| {
            home.save_staged_pack(&source, &filename, &save_error)
        });
        line.append(&save);
        let open = button(&words.open_with, false);
        let source = pack.path;
        let launch_error = error.clone();
        self.on_click(&open, move |home| {
            launch_error.set_visible(false);
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&source)));
            launcher.set_always_ask(true);
            let error = launch_error.clone();
            launcher.launch(Some(&home.window), gio::Cancellable::NONE, move |result| {
                if let Err(problem) = result
                    && !dismissed(&problem)
                {
                    pack_error(&error);
                }
            });
        });
        line.append(&open);
        if let Some(text) = pack.text {
            let copy = button(&words.copy_pack, false);
            let copied = words.list_copied.clone();
            self.on_click(&copy, move |home| {
                if home
                    .window
                    .clipboard()
                    .set_content(Some(&crate::citation_content(&text, pack.html.as_deref(), None)))
                    .is_ok()
                {
                    error.set_label(&copied);
                    error.remove_css_class("error");
                    error.set_visible(true);
                } else {
                    pack_error(&error);
                }
            });
            line.append(&copy);
        }
        let handoff = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        handoff.append(&line);
        let uploads = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        handoff.append(&uploads);
        for offer in pack.uploads {
            let review = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
            review.append(&label(&offer.review));
            if let Some(confirmation) = offer.confirmation {
                let upload = button(&offer.label, false);
                let group = uploads.downgrade();
                self.on_click(&upload, move |home| {
                    if !home.busy.get()
                        && let Some(group) = group.upgrade()
                        && group.is_visible()
                    {
                        // Retain the staged pack for local Save and Open With.
                        group.set_visible(false);
                        home.run(HomeWork::Upload {
                            confirmation: confirmation.clone(),
                        });
                    }
                });
                review.append(&upload);
            }
            uploads.append(
                &gtk::Expander::builder()
                    .label(&offer.destination)
                    .child(&review)
                    .build(),
            );
        }
        content.append(&handoff);
        dialog.present(Some(&self.window));
    }

    pub(super) fn upload_result(&self, words: &HomeWords, message: &str, link: Option<&str>) {
        let (dialog, content) = pack_dialog(&words.share_pack);
        content.append(&label(message));
        if let Some(link) = link {
            content.append(&gtk::LinkButton::with_label(link, &words.open_upload));
        }
        dialog.present(Some(&self.window));
    }

    fn save_staged_pack(&self, source: &str, filename: &str, error: &gtk::Label) {
        error.set_visible(false);
        let folder = std::path::Path::new(source).is_dir();
        let source = gio::File::for_path(source);
        let filename = filename.to_owned();
        let dialog = gtk::FileDialog::builder().initial_name(&filename).modal(true).build();
        let error = error.clone();
        let save = move |chosen: Result<gio::File, glib::Error>| {
            let destination = match chosen {
                Ok(destination) => destination,
                Err(problem) => {
                    if !dismissed(&problem) {
                        pack_error(&error);
                    }
                    return;
                }
            };
            let destination = if folder {
                destination.child(&filename)
            } else {
                destination
            };
            glib::spawn_future_local(async move {
                if !matches!(
                    gio::spawn_blocking(move || save_pack(&source, &destination, folder)).await,
                    Ok(Ok(()))
                ) {
                    pack_error(&error);
                }
            });
        };
        if folder {
            dialog.select_folder(Some(&self.window), gio::Cancellable::NONE, save);
        } else {
            dialog.save(Some(&self.window), gio::Cancellable::NONE, save);
        }
    }
}

fn pack_dialog(title: &str) -> (adw::Dialog, gtk::Box) {
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(520)
        .content_height(520)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let content = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
    content.set_margin_start(design::GAP_SECTION);
    content.set_margin_end(design::GAP_SECTION);
    content.set_margin_bottom(design::GAP_SECTION);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build();
    toolbar.set_content(Some(&scroll));
    dialog.set_child(Some(&toolbar));
    (dialog, content)
}

fn pack_toggle(rows: &adw::PreferencesGroup, title: &str, active: bool) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder().title(title).active(active).build();
    rows.add(&row);
    row
}

fn pack_error(label: &gtk::Label) {
    label.set_label(&word("picker-native-request-failed"));
    label.add_css_class("error");
    label.set_visible(true);
}

fn dismissed(error: &glib::Error) -> bool {
    error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled)
}

/// Only Save File asks permission to replace. A folder picker only chooses a parent.
fn save_pack(source: &gio::File, destination: &gio::File, folder: bool) -> Result<(), glib::Error> {
    if folder {
        copy_pack(source, destination)
    } else {
        source.copy(destination, gio::FileCopyFlags::OVERWRITE, gio::Cancellable::NONE, None)
    }
}

fn copy_pack(source: &gio::File, destination: &gio::File) -> Result<(), glib::Error> {
    let cancel = gio::Cancellable::NONE;
    if source.query_file_type(gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, cancel) != gio::FileType::Directory {
        return source.copy(destination, gio::FileCopyFlags::NONE, cancel, None);
    }
    destination.make_directory(cancel)?;
    let children = source.enumerate_children("standard::name", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, cancel)?;
    while let Some(child) = children.next_file(cancel)? {
        let name = child.name();
        copy_pack(&source.child(&name), &destination.child(&name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_copies_staged_bytes_without_replacing_an_existing_pack() {
        let folder = glib::mkdtemp(std::env::temp_dir().join("ibis-pack-test-XXXXXX")).unwrap();
        let staged = folder.join("stage");
        std::fs::create_dir(&staged).unwrap();
        std::fs::write(staged.join("reading-list.txt"), b"Invented reference").unwrap();
        let saved = folder.join("saved");
        let source = gio::File::for_path(&staged);
        let destination = gio::File::for_path(&saved);
        save_pack(&source, &destination, true).unwrap();
        std::fs::write(staged.join("reading-list.txt"), b"New pack").unwrap();
        assert!(save_pack(&source, &destination, true).is_err());
        assert_eq!(
            std::fs::read(saved.join("reading-list.txt")).unwrap(),
            b"Invented reference"
        );
        assert_eq!(std::fs::read(staged.join("reading-list.txt")).unwrap(), b"New pack");
        // A single file replaces the one the person agreed to replace.
        let list = folder.join("list.txt");
        std::fs::write(&list, b"Old list").unwrap();
        let file = gio::File::for_path(staged.join("reading-list.txt"));
        let target = gio::File::for_path(&list);
        // The staged folder could have become a file while the chooser was open.
        assert!(save_pack(&file, &target, true).is_err());
        assert_eq!(std::fs::read(&list).unwrap(), b"Old list");
        assert!(save_pack(&file, &destination, false).is_err());
        save_pack(&file, &target, false).unwrap();
        assert_eq!(std::fs::read(&list).unwrap(), b"New pack");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
