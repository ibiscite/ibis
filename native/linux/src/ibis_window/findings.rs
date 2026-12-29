use super::record_fields::{entry, issue};
use super::*;
use ibis_core::contract::home::{HomeCorrections, HomeForm, RecordValue, ReviewKind};

impl Home {
    pub(super) fn home_action(self: &Rc<Self>, action: &HomeAction, finding: Option<usize>) -> gtk::Button {
        let control = button(&action.label, false);
        control.set_widget_name(&action.label_id);
        control.set_valign(gtk::Align::Center);
        control.set_tooltip_text(Some(&action.help));
        control.update_property(&[
            gtk::accessible::Property::Label(&action.label),
            gtk::accessible::Property::Description(&action.help),
        ]);
        let action = action.clone();
        self.on_click(&control, move |home| home.activate_home_action(action.clone(), finding));
        control
    }

    pub(super) fn activate_home_action(self: &Rc<Self>, action: HomeAction, finding: Option<usize>) {
        match action.target {
            HomeTarget::SaveRevision { file, offer } => {
                self.save(
                    format!("{}.{}", file.basename, file.extension),
                    move |destination, _| HomeWork::SaveRevision { offer, destination },
                );
            }
            HomeTarget::Run { offer, clears_report } => {
                if clears_report && !self.busy.get() {
                    self.clear_document_report();
                }
                self.run(HomeWork::Offered { offer });
            }
            HomeTarget::Change { offer, recheck } => self.preview(finding, recheck, offer),
            HomeTarget::OpenDocument { path } => self.launch_file(&path),
            HomeTarget::Reveal { path } => self.reveal(&path),
            HomeTarget::OpenLink { url } => {
                gtk::UriLauncher::new(&url).launch(Some(&self.window), gio::Cancellable::NONE, self.launch_result());
            }
            HomeTarget::OpenReference { item } => self.run(HomeWork::OpenReference { item }),
            HomeTarget::CheckDocument { path } => self.run(HomeWork::CheckDocument { path }),
            HomeTarget::CompareReply { path, extensions } => {
                self.pick_local_file(&action.label, &extensions, move |home, reply| {
                    if !home.busy.get() && home.document.borrow().as_ref().is_some_and(|doc| doc.path == path) {
                        home.clear_document_report();
                        home.run_in(HomeWork::CompareReply { path, reply }, HomeSection::ThisDocument);
                    }
                });
            }
            HomeTarget::CopyReply { text, message } => {
                self.copy(&text, None, None, &message, HomeSection::ThisDocument);
                self.render();
            }
            HomeTarget::Merge { extensions } => self.choose_merge(&action.label, &extensions),
            HomeTarget::CheckLibrary {} => self.run(HomeWork::CheckLibrary {}),
        }
    }

    /// A report's form. What is typed is kept in the report, so drawing the page again keeps it.
    fn report_form(self: &Rc<Self>, form: &HomeForm) -> adw::PreferencesGroup {
        let group = adw::PreferencesGroup::new();
        let submit = button(&form.submit, true);
        submit.set_widget_name("home-form-submit");
        submit.set_halign(gtk::Align::Start);
        submit.set_margin_top(design::GAP_RELATED);
        submit.set_tooltip_text(Some(&form.help));
        submit.update_property(&[gtk::accessible::Property::Description(&form.help)]);
        let mut focus = None;
        for (index, field) in form.fields.iter().enumerate() {
            let input = entry(&field.label, &field.value);
            input.set_widget_name(&format!("home-form-{}", field.id));
            input.set_visible(field.visible);
            input.connect_changed(glib::clone!(
                #[weak(rename_to = home)]
                self,
                move |input| {
                    if let Some(report) = &mut home.reports.borrow_mut()[slot(HomeSection::ThisDocument)]
                        && let Some(field) = report.form.as_mut().and_then(|form| form.fields.get_mut(index))
                    {
                        field.value = input.text().into();
                    }
                }
            ));
            input.connect_entry_activated(glib::clone!(
                #[weak]
                submit,
                move |_| submit.emit_clicked()
            ));
            group.add(&input);
            issue(&group, &input, &field.problem, &mut focus);
        }
        if let Some(invalid) = focus {
            glib::idle_add_local_once(move || {
                invalid.grab_focus();
            });
        }
        self.on_click(&submit, |home| {
            let answer = home.reports.borrow()[slot(HomeSection::ThisDocument)]
                .as_ref()
                .and_then(|report| report.form.as_ref())
                .map(|form| HomeWork::Answered {
                    offer: form.offer,
                    values: form
                        .fields
                        .iter()
                        .map(|field| RecordValue {
                            id: field.id.clone(),
                            value: field.value.clone(),
                        })
                        .collect(),
                });
            if let Some(answer) = answer {
                home.run_in(answer, HomeSection::ThisDocument);
            }
        });
        group.add(&submit);
        group
    }

    /// Page corrections to tick one by one, and the copy that gets the ticked ones.
    fn corrections(self: &Rc<Self>, corrections: &HomeCorrections) -> adw::PreferencesGroup {
        let offer = corrections.offer;
        let mut ticked = self.ticked.borrow_mut();
        if ticked.as_ref().is_none_or(|(shown, _)| *shown != offer) {
            *ticked = Some((offer, HashSet::new()));
        }
        let chosen = ticked.as_ref().map(|(_, chosen)| chosen.clone()).unwrap_or_default();
        drop(ticked);
        let group = adw::PreferencesGroup::builder().title(&corrections.title).build();
        let save = button(&corrections.save, true);
        save.set_widget_name("home-corrections-save");
        save.set_halign(gtk::Align::Start);
        save.set_margin_top(design::GAP_RELATED);
        save.set_tooltip_text(Some(&corrections.help));
        save.update_property(&[gtk::accessible::Property::Description(&corrections.help)]);
        for row in &corrections.rows {
            let check = gtk::CheckButton::builder()
                .active(chosen.contains(&row.id))
                .valign(gtk::Align::Center)
                .build();
            check.set_widget_name(&format!("home-correction-{}", row.id));
            let id = row.id.clone();
            check.connect_toggled(glib::clone!(
                #[weak(rename_to = home)]
                self,
                #[weak]
                save,
                move |check| {
                    if let Some((_, chosen)) = home.ticked.borrow_mut().as_mut() {
                        if check.is_active() {
                            chosen.insert(id.clone());
                        } else {
                            chosen.remove(&id);
                        }
                        save.set_sensitive(!chosen.is_empty());
                    }
                }
            ));
            let line = adw::ActionRow::builder()
                .use_markup(false)
                .title(&row.text)
                .subtitle(format!(
                    "\u{2212} {}\n+ {}\n{}",
                    row.line.before, row.line.after, row.location
                ))
                .activatable_widget(&check)
                .build();
            line.add_prefix(&check);
            group.add(&line);
        }
        let file = format!("{}.{}", corrections.file.basename, corrections.file.extension);
        let rows: Vec<_> = corrections.rows.iter().map(|row| row.id.clone()).collect();
        self.on_click(&save, move |home| {
            let chosen: Vec<_> = home
                .ticked
                .borrow()
                .as_ref()
                .filter(|(shown, _)| *shown == offer)
                .map(|(_, chosen)| rows.iter().filter(|id| chosen.contains(*id)).cloned().collect())
                .unwrap_or_default();
            if chosen.is_empty() {
                return;
            }
            home.save(file.clone(), move |destination, replace| HomeWork::SaveCorrections {
                offer,
                chosen,
                destination,
                replace,
            });
        });
        save.set_sensitive(!chosen.is_empty());
        group.add(&save);
        group
    }

    pub(super) fn report(
        self: &Rc<Self>,
        page: &gtk::Box,
        model: &HomeModel,
        actions: &gio::SimpleActionGroup,
        report: &HomeReport,
        output: bool,
    ) {
        let words = &model.words;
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
        page.append(&line);
        if let Some(note) = &report.note {
            page.append(&label(note));
        }
        if let Some(form) = &report.form {
            page.append(&self.report_form(form));
        }
        if let Some(corrections) = &report.corrections {
            page.append(&self.corrections(corrections));
        }
        let mut active = None;
        let mut review_next = None;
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
                    review_next = Some(start);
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
                        home.run(HomeWork::RecheckDocument { path: path.clone() })
                    });
                    controls.append(&check);
                }
                ReviewKind::Finding => {}
            }
            if review_next.is_none() {
                page.append(&controls);
            }
        }
        for action in &report.actions {
            page.append(&self.home_action(action, None));
        }
        if let Some(action) = &report.batch {
            let control = self.home_action(action, None);
            if let Some(batch) = &action.batch {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&batch.name).as_str())
                    .subtitle(glib::markup_escape_text(&batch.entries).as_str())
                    .build();
                row.add_suffix(&control);
                let group = adw::PreferencesGroup::new();
                group.add(&row);
                page.append(&group);
            } else {
                page.append(&control);
            }
            if let Some(review) = self.inline_review(model, None) {
                page.append(&review);
            }
        }
        if !report.findings.is_empty() {
            let group = adw::PreferencesGroup::new();
            if report.tools.is_some() || output {
                group.set_title(&words.needs_attention);
                group.set_header_suffix(review_next.as_ref());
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
                if let Some(line) = finding.action.as_ref().and_then(|action| action.line.as_ref()) {
                    if !detail.is_empty() {
                        detail.push('\n');
                    }
                    detail.push_str(&format!("\u{2212} {}\n+ {}", line.before, line.after));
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
            page.append(&group);
        }
        if !report.citations.is_empty() {
            let group = adw::PreferencesGroup::builder().title(&words.citations).build();
            for (group_index, citation) in report.citations.iter().enumerate() {
                let detail = std::iter::once(citation.place.as_str())
                    .chain(citation.works.iter().map(String::as_str))
                    .chain(citation.revisions.iter().map(String::as_str))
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
            page.append(&group);
        }
        for file in &report.files {
            page.append(&label(file));
        }
        if report.tools.is_some() {
            self.show_bibliography(words, HomeSection::ThisDocument);
        }
    }
}
