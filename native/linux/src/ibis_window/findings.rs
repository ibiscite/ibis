use super::*;
use ibis_core::contract::home::{HomeAction, HomeTarget};
use ibis_engine::request::{CitedAs, ItemSelector};

impl Home {
    pub(super) fn home_action(self: &Rc<Self>, action: &HomeAction, finding: Option<usize>) -> gtk::Button {
        let control = button(&action.label, matches!(action.target, HomeTarget::CheckDocument { .. }));
        control.set_widget_name(&action.label_id);
        control.set_valign(gtk::Align::Center);
        control.set_tooltip_text(Some(&action.help));
        control.update_property(&[
            gtk::accessible::Property::Label(&action.accessible_name),
            gtk::accessible::Property::Description(&action.help),
        ]);
        let action = action.clone();
        self.on_click(&control, move |home| home.activate_home_action(action.clone(), finding));
        control
    }

    fn activate_home_action(self: &Rc<Self>, action: HomeAction, finding: Option<usize>) {
        let revision = action.revision;
        match action.target {
            HomeTarget::Add { file, entries, path } => {
                let file = PathBuf::from(file);
                let entries: Vec<_> = entries
                    .into_iter()
                    .map(|entry| CitedAs {
                        key: entry.key,
                        item: ItemSelector::Id(entry.item),
                    })
                    .collect();
                self.preview(finding, Some(path), move |apply| BibRequest::Add {
                    path: file.clone(),
                    entries: entries.clone(),
                    apply,
                    revision: Some(revision),
                });
            }
            HomeTarget::Rename {
                path, line, from, to, ..
            } => {
                self.run(HomeWork::RenameKey {
                    path,
                    line,
                    from,
                    to,
                    revision,
                });
            }
            HomeTarget::ZoteroCollection { path, library, confirm, .. } => {
                self.run(HomeWork::ZoteroCollection { path, library, confirm, revision })
            }
            HomeTarget::Archive { url } => self.run(HomeWork::ArchiveLink { url, revision }),
            HomeTarget::OpenDocument { path } => {
                gtk::FileLauncher::new(Some(&gio::File::for_path(path))).launch(
                    Some(&self.window),
                    gio::Cancellable::NONE,
                    self.launch_result(),
                );
            }
            HomeTarget::Reveal { path } => self.reveal(&path),
            HomeTarget::OpenLink { url } => {
                gtk::UriLauncher::new(&url).launch(Some(&self.window), gio::Cancellable::NONE, self.launch_result());
            }
            HomeTarget::CheckDocument { path } => self.run(HomeWork::CheckDocument { path }),
            HomeTarget::CheckLibrary {} => self.run(HomeWork::CheckLibrary {}),
            HomeTarget::TidyFile { path } => self.preview_library_tool(path, true, false, false),
            HomeTarget::RenameFiles { path } => self.preview_library_tool(path, false, true, false),
            HomeTarget::FreePdfs { path } => self.preview_library_tool(path, false, false, true),
        }
    }

    pub(super) fn report(self: &Rc<Self>, model: &HomeModel, report: &HomeReport) {
        let words = &model.words;
        self.page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let line = buttons();
        let message = label(&report.message);
        message.set_hexpand(true);
        line.append(&message);
        if let Some(path) = report.saved.clone() {
            let reveal = button(&words.reveal_file, false);
            reveal.set_valign(gtk::Align::Center);
            self.on_click(&reveal, move |home| home.reveal(&path));
            line.append(&reveal);
        }
        self.page.append(&line);
        if let Some(note) = &report.note {
            self.page.append(&label(note));
        }
        for action in &report.actions {
            self.page.append(&self.home_action(action, None));
        }
        if let Some(action) = &report.batch {
            let control = self.home_action(action, None);
            if let HomeTarget::Add { file, entries, .. } = &action.target {
                let file = std::path::Path::new(file);
                let keys = entries
                    .iter()
                    .map(|entry| entry.key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&file.file_name().unwrap_or_default().to_string_lossy()).as_str())
                    .subtitle(glib::markup_escape_text(&keys).as_str())
                    .build();
                row.add_suffix(&control);
                let group = adw::PreferencesGroup::new();
                group.add(&row);
                self.page.append(&group);
            } else {
                self.page.append(&control);
            }
            if let Some(review) = self.inline_review(model, None) {
                self.page.append(&review);
            }
        }
        if !report.findings.is_empty() {
            let group = adw::PreferencesGroup::new();
            for (index, finding) in report.findings.iter().enumerate() {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&finding.text).as_str())
                    .title_selectable(true)
                    .build();
                let mut detail = finding.location.clone().unwrap_or_default();
                if let Some(HomeAction {
                    target: HomeTarget::Rename { before, after, .. },
                    ..
                }) = &finding.action
                {
                    if !detail.is_empty() {
                        detail.push('\n');
                    }
                    detail.push_str(&format!("\u{2212} {before}\n+ {after}"));
                }
                row.set_subtitle(&glib::markup_escape_text(&detail));
                if let Some(review) = self.inline_review(model, Some(index)) {
                    group.add(&row);
                    review.set_margin_top(design::GAP_RELATED);
                    review.set_margin_bottom(design::GAP_RELATED);
                    review.set_margin_start(design::GAP_GROUP);
                    review.set_margin_end(design::GAP_GROUP);
                    group.add(&adw::PreferencesRow::builder().child(&review).build());
                    continue;
                }
                if let Some(action) = &finding.action {
                    row.add_suffix(&self.home_action(action, Some(index)));
                }
                group.add(&row);
            }
            self.page.append(&group);
        }
        if !report.citations.is_empty() {
            let group = adw::PreferencesGroup::builder().title(&words.citations).build();
            for citation in &report.citations {
                let detail = std::iter::once(citation.place.as_str())
                    .chain(citation.works.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                group.add(
                    &adw::ActionRow::builder()
                        .title(glib::markup_escape_text(&citation.text).as_str())
                        .subtitle(glib::markup_escape_text(&detail).as_str())
                        .title_selectable(true)
                        .build(),
                );
            }
            self.page.append(&group);
        }
        for file in &report.files {
            self.page.append(&label(file));
        }
    }
}
