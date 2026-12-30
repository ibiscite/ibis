use super::*;
use ibis_core::contract::preview::PreviewLinkDialog as Proposal;
use ibis_engine::preview::contract::{PreviewLinkCommand as Command, PreviewLinkRequest};
use tokio::sync::mpsc;

impl Reader {
    pub(super) fn apply_link(self: &Rc<Self>, reply: Reply) {
        if let Reply::Linked {
            doc,
            title,
            authors,
            year,
            ..
        } = reply
            && self.doc.get() == Some(doc)
        {
            self.show_reference(&title, authors, year);
            self.link.set_visible(false);
            self.refresh_citation();
        }
    }

    pub(super) fn show_reference(&self, title: &str, authors: Option<String>, year: Option<String>) {
        self.title.set_label(title);
        if let Some(window) = self.window.upgrade() {
            window.set_title(Some(title));
        }
        let byline = [authors, year].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        self.byline.set_label(&byline);
        self.byline.set_visible(!byline.is_empty());
        self.scroll.update_property(&[gtk::accessible::Property::Label(title)]);
    }
}

struct Sheet {
    dialog: adw::Dialog,
    search: gtk::SearchEntry,
    notice: gtk::Label,
    count: gtk::Label,
    error: gtk::Label,
    rows: gtk::StringList,
    selection: gtk::SingleSelection,
    list: gtk::ListView,
    create: gtk::ToggleButton,
    create_selected: Cell<bool>,
    confirm: gtk::Button,
    cancel: gtk::Button,
    drawing: Cell<bool>,
    closed: Cell<bool>,
    revision: Cell<u64>,
    turn: Cell<u64>,
}

struct Event {
    revision: u64,
    confirm_turn: Option<u64>,
    command: Command,
}

impl Sheet {
    fn new(value: &Proposal) -> Rc<Self> {
        let dialog = adw::Dialog::builder().content_width(520).content_height(480).build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::new();
        header.set_show_end_title_buttons(false);
        header.set_show_start_title_buttons(false);
        let cancel = gtk::Button::new();
        let confirm = gtk::Button::new();
        confirm.add_css_class("suggested-action");
        header.pack_start(&cancel);
        header.pack_end(&confirm);
        view.add_top_bar(&header);
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        body.set_margin_start(design::GAP_SECTION);
        body.set_margin_end(design::GAP_SECTION);
        body.set_margin_bottom(design::GAP_SECTION);
        let search = gtk::SearchEntry::new();
        search.set_text(&value.query);
        body.append(&search);
        let notice = gtk::Label::builder().wrap(true).build();
        let error = gtk::Label::builder().wrap(true).build();
        error.add_css_class("error");
        let count = gtk::Label::builder().wrap(true).build();
        body.append(&notice);
        body.append(&error);
        body.append(&count);
        let rows = gtk::StringList::new(&[]);
        let selection = gtk::SingleSelection::new(Some(rows.clone()));
        selection.set_autoselect(false);
        // Only the engine clears the choice.
        selection.set_can_unselect(false);
        let list = gtk::ListView::new(Some(selection.clone()), Some(crate::ibis_window::reference_rows(true)));
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        body.append(&scroll);
        let create = gtk::ToggleButton::new();
        body.append(&create);
        view.set_content(Some(&body));
        dialog.set_child(Some(&view));
        AdwDialogExt::set_focus(&dialog, Some(&search));
        let sheet = Rc::new(Self {
            dialog,
            search,
            notice,
            count,
            error,
            rows,
            selection,
            list,
            create,
            create_selected: Cell::new(false),
            confirm,
            cancel,
            drawing: Cell::new(false),
            closed: Cell::new(false),
            revision: Cell::new(0),
            turn: Cell::new(value.turn),
        });
        sheet.draw(value);
        sheet
    }

    fn draw(&self, value: &Proposal) {
        self.drawing.set(true);
        self.dialog.set_title(&value.title);
        self.search.set_placeholder_text(Some(&value.search_label));
        self.search
            .update_property(&[gtk::accessible::Property::Label(&value.search_label)]);
        self.notice.set_visible(value.notice.is_some());
        self.notice.set_label(value.notice.as_deref().unwrap_or_default());
        self.error.set_visible(false);
        self.count.set_label(value.empty.as_ref().unwrap_or(&value.count_label));
        self.list
            .update_property(&[gtk::accessible::Property::Label(&value.count_label)]);
        let labels = value
            .rows
            .iter()
            .map(|row| {
                [&row.title, &row.byline, &row.source]
                    .into_iter()
                    .chain(row.reason.iter())
                    .filter(|s| !s.is_empty())
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect::<Vec<_>>();
        let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
        self.rows.splice(0, self.rows.n_items(), &labels);
        self.selection
            .set_selected(value.chosen.unwrap_or(gtk::INVALID_LIST_POSITION));
        if let Some(index) = value.chosen
            && self.list.is_mapped()
        {
            self.list.scroll_to(index, gtk::ListScrollFlags::empty(), None);
        }
        self.create.set_child(Some(
            &gtk::Label::builder().label(&value.create_label).wrap(true).build(),
        ));
        self.create
            .update_property(&[gtk::accessible::Property::Label(&value.create_label)]);
        self.create.set_sensitive(value.create_enabled);
        self.create_selected.set(value.create_selected);
        self.create.set_active(value.create_selected);
        self.confirm.set_label(&value.confirm_label);
        self.turn.set(value.turn);
        self.confirm.set_sensitive(value.confirm_enabled);
        self.cancel.set_label(&value.cancel_label);
        self.drawing.set(false);
    }

    fn events(self: &Rc<Self>) -> mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        let weak = Rc::downgrade(self);
        let send = Rc::new(move |command| {
            let Some(sheet) = weak.upgrade() else { return };
            if sheet.closed.get() || sheet.drawing.get() {
                return;
            }
            let confirm_turn = if matches!(command, Command::Confirm {}) {
                if !sheet.confirm.is_sensitive() {
                    return;
                }
                Some(sheet.turn.get())
            } else {
                None
            };
            sheet.confirm.set_sensitive(false);
            if matches!(command, Command::Cancel {}) {
                sheet.closed.set(true);
                sheet.revision.set(sheet.revision.get() + 1);
            } else if matches!(command, Command::Search { .. }) {
                sheet.revision.set(sheet.revision.get() + 1);
                sheet.rows.splice(0, sheet.rows.n_items(), &[]);
                sheet.count.set_label("");
                sheet.list.update_property(&[gtk::accessible::Property::Label(
                    &sheet.search.placeholder_text().unwrap_or_default(),
                )]);
            }
            let _ = tx.send(Event {
                revision: sheet.revision.get(),
                confirm_turn,
                command,
            });
        });
        let search = send.clone();
        self.search.connect_changed(move |field| {
            search(Command::Search {
                query: field.text().into(),
            })
        });
        let select = send.clone();
        self.selection.connect_selected_notify(move |model| {
            let row = model.selected();
            if row != gtk::INVALID_LIST_POSITION {
                select(Command::Choose { row })
            }
        });
        let create = send.clone();
        let weak = Rc::downgrade(self);
        self.create.connect_clicked(move |button| {
            if let Some(sheet) = weak.upgrade() {
                button.set_active(sheet.create_selected.get());
                create(Command::Create {});
            }
        });
        let confirm = send.clone();
        self.confirm.connect_clicked(move |_| confirm(Command::Confirm {}));
        // SearchEntry emits these after its input method has had the key.
        let activate = send.clone();
        self.search.connect_activate(move |_| activate(Command::Confirm {}));
        let cancel = self.cancel.clone();
        self.search.connect_stop_search(move |_| cancel.emit_clicked());
        let keys = gtk::EventControllerKey::new();
        let navigate = send.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            if modifiers.intersects(gtk::accelerator_get_default_mod_mask()) {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::Up => navigate(Command::Previous {}),
                gdk::Key::Down => navigate(Command::Next {}),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.search.add_controller(keys);
        let dialog = self.dialog.downgrade();
        let cancel = send.clone();
        self.cancel.connect_clicked(move |_| {
            cancel(Command::Cancel {});
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        });
        self.dialog.connect_closed(move |_| send(Command::Cancel {}));
        rx
    }
}

/// Whether a citation waited for the link that was made.
pub(super) async fn present(reader: Rc<Reader>, window: &adw::ApplicationWindow, mut value: Proposal) -> bool {
    let Some(drawn) = reader.drawn() else {
        return false;
    };
    let current = || reader.current(drawn);
    let sheet = Sheet::new(&value);
    let mut events = sheet.events();
    sheet.dialog.present(Some(window));
    let doc = value.doc;
    let mut turn = value.turn;
    while let Some(Event {
        revision,
        confirm_turn,
        command,
    }) = events.recv().await
    {
        if revision != sheet.revision.get() {
            continue;
        }
        let cancel = matches!(command, Command::Cancel {});
        let request = PreviewLinkRequest {
            doc,
            turn: confirm_turn.unwrap_or(turn),
            command,
        };
        let result = reader.client.request_preview_link(&request, current).await;
        if !current() {
            sheet.dialog.force_close();
            return false;
        }
        let message = match result {
            Ok(Reply::Link { value: next }) if next.doc == doc => {
                // The pipe consumed this turn even if the person has typed ahead.
                turn = next.turn;
                if revision == sheet.revision.get() && sheet.search.text() == next.query {
                    if value.query != next.query {
                        sheet
                            .list
                            .announce(&next.count_label, gtk::AccessibleAnnouncementPriority::Low);
                    }
                    value = *next;
                    if events.is_empty() {
                        sheet.draw(&value);
                    }
                }
                continue;
            }
            Ok(linked @ Reply::Linked { doc: id, resume, .. }) if id == doc => {
                let _queue = reader.inputs.lock().await;
                let shown = reader.client.screen(doc, Input::Show {}, current).await;
                if revision != sheet.revision.get() || !current() {
                    sheet.dialog.force_close();
                    return false;
                }
                let Ok(screen) = shown else {
                    sheet.dialog.force_close();
                    reader.say(&word("picker-native-request-failed"));
                    return false;
                };
                reader.draw(screen, false);
                if !current() {
                    sheet.dialog.force_close();
                    return false;
                }
                reader.apply_link(linked);
                sheet.dialog.close();
                return resume;
            }
            Ok(Reply::Empty {}) if cancel => return false,
            Ok(Reply::Failure { message, .. }) => message,
            Err(error)
                if error
                    .get_ref()
                    .is_some_and(|cause| cause.is::<crate::engine::Refusal>()) =>
            {
                error.to_string()
            }
            _ => word("picker-native-request-failed"),
        };
        if cancel {
            return false;
        }
        if revision == sheet.revision.get() {
            sheet.revision.set(revision + 1);
            if turn == value.turn && sheet.search.text() == value.query {
                sheet.draw(&value);
            }
            sheet.error.set_label(&message);
            sheet.error.set_visible(true);
            sheet
                .error
                .announce(&message, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::preview::PreviewLinkRow;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn proposal_draws_the_engine_choice_and_emits_only_user_changes() {
        adw::init().unwrap();
        let mut proposal = Proposal {
            doc: 2,
            turn: 1,
            title: "Link".into(),
            search_label: "Find".into(),
            query: String::new(),
            rows: ["Tides", "Tidal Atlas"]
                .map(|title| PreviewLinkRow {
                    title: title.into(),
                    byline: "B. Reed".into(),
                    source: "Atlas".into(),
                    reason: None,
                })
                .into(),
            count_label: "2 results".into(),
            chosen: Some(1),
            empty: None,
            notice: None,
            create_label: "Create".into(),
            create_enabled: true,
            create_selected: false,
            confirm_label: "Link".into(),
            confirm_enabled: true,
            cancel_label: "Cancel".into(),
        };
        let sheet = Sheet::new(&proposal);
        let dialog_controllers = sheet.dialog.observe_controllers();
        let initial = dialog_controllers.n_items();
        let mut events = sheet.events();
        // No dialog key interceptor ahead of the focused control or IM.
        assert_eq!(dialog_controllers.n_items(), initial);
        assert_eq!(sheet.selection.selected(), 1);
        assert!(gtk::test_accessible_has_property(
            &sheet.list,
            gtk::AccessibleProperty::Label
        ));
        sheet.selection.set_selected(0);
        assert!(matches!(events.try_recv().unwrap().command, Command::Choose { row: 0 }));
        sheet.search.emit_by_name::<()>("activate", &[]);
        assert!(events.try_recv().is_err());
        proposal.chosen = None;
        proposal.create_selected = true;
        sheet.draw(&proposal);
        assert!(sheet.create.is_active());
        assert!(events.try_recv().is_err());
        sheet.search.set_text("tide");
        assert!(matches!(events.try_recv().unwrap().command, Command::Search { query } if query == "tide"));
        assert_eq!(sheet.rows.n_items(), 0);
        sheet.search.emit_by_name::<()>("activate", &[]);
        sheet.confirm.emit_clicked();
        assert!(events.try_recv().is_err());
        proposal.query = "tide".into();
        proposal.turn = 3;
        sheet.draw(&proposal);
        sheet.search.emit_by_name::<()>("activate", &[]);
        let event = events.try_recv().unwrap();
        assert!(matches!(event.command, Command::Confirm {}));
        assert_eq!(event.confirm_turn, Some(3));
        let parent = adw::Window::new();
        sheet.dialog.present(Some(&parent));
        sheet.cancel.emit_clicked();
        assert!(matches!(events.try_recv().unwrap().command, Command::Cancel {}));
        parent.destroy();
    }
}
