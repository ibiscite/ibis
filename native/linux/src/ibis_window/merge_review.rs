//! Keep the dialog and its scroll position while the engine updates a choice.
use super::*;
use ibis_core::contract::home::{HomeLibraryChange, HomeMergeView};

#[derive(Clone, PartialEq)]
enum Row {
    Group(String, String, String),
    Note(String),
    Tick {
        id: usize,
        label: String,
        taken: bool,
        enabled: bool,
        details: Option<(String, Vec<String>)>,
    },
}

pub(super) struct Sheet {
    dialog: adw::Dialog,
    error: gtk::Label,
    message: gtk::Label,
    heading: gtk::Label,
    apply: gtk::Button,
    cancel: gtk::Button,
    actions: gtk::Box,
    rows: gio::ListStore,
    scroll: gtk::ScrolledWindow,
    revision: Cell<u64>,
    preview: Cell<bool>,
    focus: Cell<Option<usize>>,
}

impl Home {
    pub(super) fn dismiss_merge(&self) {
        let sheet = self.library.merge.take();
        if let Some(sheet) = sheet {
            sheet.dialog.force_close();
        }
    }

    pub(super) fn pick_local_file(
        self: &Rc<Self>,
        title: &str,
        extensions: &[String],
        answer: impl FnOnce(&Rc<Home>, String) + 'static,
    ) {
        let filter = crate::settings::files_named(extensions);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let picker = gtk::FileDialog::builder()
            .title(title.trim_end_matches('…'))
            .filters(&filters)
            .default_filter(&filter)
            .build();
        let weak = Rc::downgrade(self);
        let source = self.library.source_generation.get();
        picker.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let Some(home) = weak.upgrade()
                && source == home.library.source_generation.get()
                && let Some(path) = result.ok().and_then(crate::local_path)
                && home.window.is_visible()
            {
                answer(&home, path);
            }
        });
    }

    pub(super) fn choose_merge(self: &Rc<Self>, title: &str, extensions: &[String]) {
        self.pick_local_file(title, extensions, |home, path| {
            home.change_library(HomeLibraryChange::ReadMerge { path })
        });
    }

    pub(super) fn merge_dialog(self: &Rc<Self>, review: HomeMergeView) {
        let current = self.library.merge.borrow().clone();
        if let Some(sheet) = current {
            sheet.draw(self, review);
        } else {
            let sheet = Sheet::new(self);
            sheet.draw(self, review);
            self.library.merge.replace(Some(sheet.clone()));
            sheet.dialog.present(Some(&self.window));
        }
    }
}

impl Sheet {
    fn new(home: &Rc<Home>) -> Rc<Self> {
        let dialog = adw::Dialog::builder().content_width(660).content_height(540).build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button("", false);
        let apply = button("", true);
        let actions = buttons();
        let heading = label("");
        heading.add_css_class("heading");
        let error = label("");
        error.add_css_class("error");
        error.set_visible(false);
        let message = label("");
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        body.set_margin_start(design::GAP_GROUP);
        body.set_margin_end(design::GAP_GROUP);
        body.set_margin_bottom(design::GAP_GROUP);
        // Long file names need the full width below the buttons.
        header.set_title_widget(Some(&gtk::Label::new(None)));
        body.append(&heading);
        body.append(&error);
        body.append(&message);
        let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(rows.clone()))), Some(factory.clone()));
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        body.append(&scroll);
        body.append(&actions);
        header.pack_start(&cancel);
        header.pack_end(&apply);
        view.add_top_bar(&header);
        view.set_content(Some(&body));
        dialog.set_child(Some(&view));
        dialog.set_default_widget(Some(&apply));
        let sheet = Rc::new(Self {
            dialog,
            apply,
            cancel,
            actions,
            heading,
            message,
            error,
            rows,
            scroll,
            revision: Cell::default(),
            preview: Cell::default(),
            focus: Cell::default(),
        });
        let weak = Rc::downgrade(&sheet);
        let owner = Rc::downgrade(home);
        factory.connect_bind(move |_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>()
                && let Some(data) = item.item().and_downcast::<glib::BoxedAnyObject>()
                && let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade())
            {
                item.set_focusable(false);
                item.set_activatable(false);
                item.set_child(Some(&sheet.row(&home, &data.borrow::<Row>())));
            }
        });
        factory.connect_unbind(|_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
                item.set_child(None::<&gtk::Widget>);
            }
        });
        let weak = Rc::downgrade(&sheet);
        home.on_click(&sheet.apply, move |home| {
            if let Some(sheet) = weak.upgrade() {
                sheet.send(
                    home,
                    HomeLibraryChange::ApplyMerge {
                        revision: sheet.revision.get(),
                    },
                );
            }
        });
        let weak = sheet.dialog.downgrade();
        sheet.cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
        let owner = Rc::downgrade(home);
        sheet.dialog.connect_closed(move |dialog| {
            if let Some(home) = owner.upgrade() {
                let closed = home.library.merge.borrow_mut().take_if(|s| s.dialog == *dialog);
                if closed.is_some() && !home.busy.get() {
                    home.resume_files();
                }
            }
        });
        sheet
    }

    fn send(&self, home: &Rc<Home>, change: HomeLibraryChange) {
        if !self.dialog.can_close() {
            return;
        }
        self.error.set_visible(false);
        self.dialog.set_sensitive(false);
        home.save_from(self.dialog.clone(), self.error.clone(), change);
    }

    fn row(self: &Rc<Self>, home: &Rc<Home>, row: &Row) -> gtk::Widget {
        let widget: gtk::Widget = match row {
            Row::Group(title, first, second) => {
                let group = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
                let heading = label(title);
                heading.add_css_class("heading");
                group.append(&heading);
                group.append(&label(first));
                group.append(&label(second));
                group.upcast()
            }
            Row::Note(text) => dim(text).upcast(),
            Row::Tick {
                id,
                label: text,
                taken,
                enabled,
                details,
            } => {
                let check = gtk::CheckButton::new();
                let title = label(text);
                title.set_selectable(false);
                check.set_child(Some(&title));
                check.update_property(&[gtk::accessible::Property::Label(text)]);
                check.set_active(*taken);
                check.set_sensitive(*enabled);
                let (id, taken) = (*id, *taken);
                if *enabled && self.focus.get() == Some(id) {
                    self.focus.set(None);
                    let target = check.downgrade();
                    glib::idle_add_local_once(move || {
                        if let Some(check) = target.upgrade()
                            && check.is_mapped()
                        {
                            check.grab_focus();
                        }
                    });
                }
                let weak = Rc::downgrade(self);
                let owner = Rc::downgrade(home);
                check.connect_toggled(move |check| {
                    if check.is_active() == taken {
                        return;
                    }
                    // Only a successful answer replaces the displayed tick.
                    check.set_active(taken);
                    if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                        sheet.focus.set(Some(id));
                        sheet.send(
                            &home,
                            HomeLibraryChange::ToggleMerge {
                                id,
                                revision: sheet.revision.get(),
                            },
                        );
                    }
                });
                if let Some((caption, lines)) = details {
                    let group = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
                    group.append(&check);
                    let disclosure = gtk::Expander::new(Some(caption));
                    disclosure.update_property(&[gtk::accessible::Property::Label(&format!("{caption} {text}"))]);
                    let contents = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
                    for line in lines {
                        contents.append(&dim(line));
                    }
                    disclosure.set_child(Some(&contents));
                    disclosure.set_expanded(!lines.is_empty());
                    let weak = Rc::downgrade(self);
                    let owner = Rc::downgrade(home);
                    disclosure.connect_expanded_notify(move |_| {
                        if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                            sheet.send(
                                &home,
                                HomeLibraryChange::MergeDetails {
                                    id,
                                    revision: sheet.revision.get(),
                                },
                            );
                        }
                    });
                    group.append(&disclosure);
                    group.upcast()
                } else {
                    check.upcast()
                }
            }
        };
        widget.set_margin_top(design::GAP_RELATED);
        widget.set_margin_bottom(design::GAP_RELATED);
        widget
    }

    fn draw(self: &Rc<Self>, home: &Rc<Home>, review: HomeMergeView) {
        let revision = review.revision;
        if self.revision.replace(revision) == 0
            || self.preview.get() != review.back.is_some()
            || review.message.is_some()
        {
            self.focus
                .set(review.lines.iter().find(|line| line.enabled).map(|line| line.id));
        }
        self.dialog.set_title(&review.heading);
        self.heading.set_label(&review.heading);
        self.cancel.set_label(&review.cancel);
        self.apply.set_label(&review.apply);
        self.apply.set_sensitive(review.can_apply);
        self.message.set_visible(review.message.is_some());
        self.message.set_label(review.message.as_deref().unwrap_or_default());
        if let Some(message) = &review.message {
            self.message
                .announce(message, gtk::AccessibleAnnouncementPriority::High);
        }
        if self.preview.replace(review.back.is_some()) != review.back.is_some() || review.message.is_some() {
            self.scroll.vadjustment().set_value(0.0);
        }
        while let Some(widget) = self.actions.first_child() {
            self.actions.remove(&widget);
        }
        if let Some(title) = review.choose_text {
            let choose = button(&title, false);
            let weak = Rc::downgrade(self);
            let extensions = review.text_extensions;
            home.on_click(&choose, move |home| {
                let weak = weak.clone();
                home.pick_local_file(&title, &extensions, move |home, path| {
                    if let Some(sheet) = weak.upgrade()
                        && revision == sheet.revision.get()
                    {
                        sheet.send(
                            home,
                            HomeLibraryChange::PreviewMergeText {
                                revision,
                                path: Some(path),
                            },
                        );
                    }
                });
            });
            self.actions.append(&choose);
        }
        if let Some(title) = review.back {
            let back = button(&title, false);
            let weak = Rc::downgrade(self);
            home.on_click(&back, move |home| {
                if let Some(sheet) = weak.upgrade() {
                    sheet.send(home, HomeLibraryChange::PreviewMergeText { revision, path: None });
                }
            });
            self.actions.append(&back);
        }
        let mut rows = Vec::new();
        rows.extend(
            review
                .clashes
                .into_iter()
                .map(|c| Row::Group(c.heading, c.ours, c.theirs)),
        );
        rows.extend(review.notes.into_iter().map(Row::Note));
        rows.extend(
            review
                .places
                .into_iter()
                .map(|p| Row::Group(p.location, p.before, p.after)),
        );
        rows.extend(review.lines.into_iter().map(|l| Row::Tick {
            id: l.id,
            label: l.label,
            taken: l.taken,
            enabled: l.enabled,
            details: l.details.map(|lines| (review.details_label.clone(), lines)),
        }));
        rows.extend(review.only_yours.into_iter().chain(review.formatting).map(Row::Note));
        self.update_rows(rows);
    }

    fn update_rows(&self, rows: Vec<Row>) {
        let before = self.rows.n_items() as usize;
        let same = |i: usize, row: &Row| {
            self.rows
                .item(i as u32)
                .and_downcast::<glib::BoxedAnyObject>()
                .is_some_and(|old| *old.borrow::<Row>() == *row)
        };
        let start = rows
            .iter()
            .take(before)
            .enumerate()
            .take_while(|(i, row)| same(*i, row))
            .count();
        let end = rows
            .iter()
            .rev()
            .take(before - start)
            .take(rows.len() - start)
            .enumerate()
            .take_while(|(i, row)| same(before - 1 - i, row))
            .count();
        let added: Vec<_> = rows[start..rows.len() - end]
            .iter()
            .cloned()
            .map(glib::BoxedAnyObject::new)
            .collect();
        self.rows.splice(start as u32, (before - start - end) as u32, &added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::home::{HomeMergeClash, HomeMergeKind, HomeMergeLine, HomeMergePlace};

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn the_same_dialog_keeps_the_list_and_draws_a_text_preview() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.Merge")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let home = IbisWindow::new(
            &app,
            Hooks {
                preview_reference: Box::new(|_, _| unreachable!()),
                open_picker: Box::new(|| unreachable!()),
                look_up: Box::new(|_, _| unreachable!()),
                use_library: Box::new(|_| unreachable!()),
                choose_library: Box::new(|_| unreachable!()),
            },
            &QuoteBar::default(),
        )
        .0;
        home.window.present();
        let mut view = HomeMergeView {
            revision: 1,
            details_label: "What this adds".into(),
            heading: "Mira.bib".into(),
            message: None,
            clashes: vec![HomeMergeClash {
                heading: "Fen".into(),
                ours: "Clouds".into(),
                theirs: "Mist".into(),
            }],
            notes: vec!["Keep yours".into()],
            lines: (0..5000)
                .map(|id| HomeMergeLine {
                    id,
                    label: format!("New work {id}"),
                    kind: HomeMergeKind::New,
                    details: Some(vec![]),
                    taken: true,
                    enabled: true,
                })
                .collect(),
            only_yours: vec!["Reeds".into()],
            formatting: Some("Spacing".into()),
            places: vec![],
            choose_text: Some("Choose".into()),
            text_extensions: vec!["tex".into()],
            back: None,
            apply: "Take these".into(),
            can_apply: true,
            cancel: "Close".into(),
        };
        home.merge_dialog(view.clone());
        let sheet = home.library.merge.borrow().clone().unwrap();
        assert_eq!(sheet.rows.n_items(), 5004);
        let row = |i| sheet.rows.item(i).and_downcast::<glib::BoxedAnyObject>().unwrap();
        let last = row(5001);
        let check = sheet
            .row(&home, &last.borrow::<Row>())
            .first_child()
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap();
        assert!(check.is_active() && check.is_sensitive());
        view.revision = 2;
        view.lines[0].taken = false;
        view.lines[0].details = Some(vec!["Publisher: Fen".into()]);
        home.merge_dialog(view.clone());
        assert_eq!(last, row(5001));
        let group = sheet.row(&home, &row(2).borrow::<Row>());
        assert!(
            group
                .last_child()
                .unwrap()
                .downcast::<gtk::Expander>()
                .unwrap()
                .is_expanded()
        );
        assert!(matches!(&*row(2).borrow::<Row>(), Row::Tick { taken: false, .. }));
        view.revision = 3;
        view.choose_text = None;
        view.back = Some("Back".into());
        view.places.push(HomeMergePlace {
            location: "Draft".into(),
            before: "@fen".into(),
            after: "@fena".into(),
        });
        view.can_apply = false;
        home.merge_dialog(view);
        assert_eq!(sheet.revision.get(), 3);
        assert!(!sheet.apply.is_sensitive());
        assert!(matches!(&*row(2).borrow::<Row>(), Row::Group(_, _, after) if after == "@fena"));
        assert!(matches!(&*row(5003).borrow::<Row>(), Row::Note(name) if name == "Reeds"));
        let source = home.library.source_generation.get();
        home.forget_library();
        assert_ne!(source, home.library.source_generation.get());
        assert!(home.library.merge.borrow().is_none());
        home.window.destroy();
    }
}
