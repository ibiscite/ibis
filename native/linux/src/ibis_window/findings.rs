use super::*;
use ibis_core::contract::home::{HomeAction, HomeTarget, ReviewKind};
use ibis_engine::request::{CitedAs, ItemSelector};

impl Home {
    pub(super) fn action_rows(self: &Rc<Self>, group: &adw::PreferencesGroup, actions: &[HomeAction]) {
        for action in actions {
            let request = action.clone();
            let row = self.button_row(&action.label, move |home| {
                home.activate_home_action(request.clone(), None)
            });
            row.set_widget_name(&action.label_id);
            row.set_tooltip_text(Some(&action.help));
            row.upcast_ref::<gtk::Widget>().update_property(&[
                gtk::accessible::Property::Label(&action.accessible_name),
                gtk::accessible::Property::Description(&action.help),
            ]);
            group.add(&row);
        }
    }

    pub(super) fn home_action(self: &Rc<Self>, action: &HomeAction, finding: Option<usize>) -> gtk::Button {
        let control = button(&action.label, false);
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
            HomeTarget::ZoteroCollection {
                path, library, confirm, ..
            } => self.run(HomeWork::ZoteroCollection {
                path,
                library,
                confirm,
                revision,
            }),
            HomeTarget::Archive { url } => self.run(HomeWork::ArchiveLink { url, revision }),
            HomeTarget::OpenDocument { path } => self.launch_file(&path),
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

    pub(super) fn report(
        self: &Rc<Self>,
        model: &HomeModel,
        actions: &gio::SimpleActionGroup,
        report: &HomeReport,
        output: bool,
    ) {
        let words = &model.words;
        self.page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let line = buttons();
        let message = label(&report.message);
        message.set_hexpand(true);
        line.append(&message);
        if let Some(path) = report.saved.clone() {
            if output {
                let open = button(&words.open_document, false);
                open.set_valign(gtk::Align::Center);
                let path = path.clone();
                self.on_click(&open, move |home| home.launch_file(&path));
                line.append(&open);
            }
            let reveal = button(&words.reveal_file, false);
            reveal.set_valign(gtk::Align::Center);
            self.on_click(&reveal, move |home| home.reveal(&path));
            line.append(&reveal);
        }
        self.page.append(&line);
        if let Some(note) = &report.note {
            self.page.append(&label(note));
        }
        let mut active = None;
        if let Some(tools) = &report.tools {
            let controls = buttons();
            let plan = &tools.review;
            let step = self
                .evidence
                .get()
                .and_then(|i| plan.evidence.get(i).map(|step| (i, step)));
            let primary = if let Some((index, step)) = step {
                active = Some(index);
                for link in [&step.previous, &step.next].into_iter().flatten() {
                    let jump = button(&link.label, false);
                    let index = link.index;
                    self.on_click(&jump, move |home| {
                        home.reviewing.take();
                        home.evidence.set(Some(index));
                        home.render();
                    });
                    controls.append(&jump);
                }
                &step.primary
            } else {
                &plan.primary
            };
            match primary.kind {
                ReviewKind::ReviewNext => {
                    let start = button(&primary.label, true);
                    self.on_click(&start, |home| {
                        home.reviewing.take();
                        home.evidence.set(Some(0));
                        home.render();
                    });
                    controls.append(&start);
                }
                ReviewKind::Bibliography => {
                    let copy = self.copy_bibliography(&primary.label, HomeSection::ThisDocument);
                    copy.set_sensitive(self.bibliographies.borrow()[slot(HomeSection::ThisDocument)].is_some());
                    controls.append(&copy);
                }
                ReviewKind::Recheck => {
                    let check = button(&primary.label, true);
                    let path = tools.path.clone();
                    self.on_click(&check, move |home| {
                        home.run(HomeWork::CheckDocument { path: path.clone() })
                    });
                    controls.append(&check);
                }
                ReviewKind::Finding => {}
            }
            self.page.append(&controls);
        }
        if !report.actions.is_empty() {
            let group = adw::PreferencesGroup::new();
            self.action_rows(&group, &report.actions);
            self.page.append(&group);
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
            if report.tools.is_some() || output {
                group.set_title(&words.needs_attention);
            }
            for (index, finding) in report.findings.iter().enumerate() {
                if active.is_some_and(|selected| selected != index) {
                    continue;
                }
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
                if !output && let Some(review) = self.inline_review(model, Some(index)) {
                    group.add(&row);
                    review.set_margin_top(design::GAP_RELATED);
                    review.set_margin_bottom(design::GAP_RELATED);
                    review.set_margin_start(design::GAP_GROUP);
                    review.set_margin_end(design::GAP_GROUP);
                    group.add(&adw::PreferencesRow::builder().child(&review).build());
                    continue;
                }
                if let Some(action) = &finding.action {
                    let control = self.home_action(action, Some(index));
                    if let Some(tools) = &report.tools
                        && active == Some(index)
                        && matches!(tools.review.evidence[index].primary.kind, ReviewKind::Finding)
                    {
                        control.add_css_class("suggested-action");
                    }
                    row.add_suffix(&control);
                }
                group.add(&row);
            }
            self.page.append(&group);
        }
        if !report.citations.is_empty() {
            let group = adw::PreferencesGroup::builder().title(&words.citations).build();
            for (group_index, citation) in report.citations.iter().enumerate() {
                let detail = std::iter::once(citation.place.as_str())
                    .chain(citation.works.iter().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join("\n");
                let row = adw::ActionRow::builder()
                    .title(&citation.text)
                    .subtitle(&detail)
                    .title_selectable(true)
                    .use_markup(false)
                    .build();
                if !citation.items.is_empty() {
                    let menu = gio::Menu::new();
                    for (index, item) in citation.items.iter().enumerate() {
                        let action = format!("citation{group_index}-open{index}");
                        let title = citation
                            .works
                            .get(index)
                            .map(String::as_str)
                            .unwrap_or(&words.open_reference);
                        menu.append(Some(title), Some(&format!("home.{action}")));
                        let item = item.clone();
                        self.action(actions, &action, move |home| {
                            home.run(HomeWork::OpenReference { item: item.clone() })
                        });
                    }
                    let open = gtk::MenuButton::builder()
                        .label(&words.open_reference)
                        .menu_model(&menu)
                        .valign(gtk::Align::Center)
                        .build();
                    row.add_suffix(&open);
                }
                group.add(&row);
            }
            self.page.append(&group);
        }
        for file in &report.files {
            self.page.append(&label(file));
        }
        if report.tools.is_some() {
            self.show_bibliography(words, HomeSection::ThisDocument);
        }
    }
}
