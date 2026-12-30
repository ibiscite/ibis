//! The page field beside Cite, already filled when the page's number is known.
use super::*;

pub(super) struct Pages {
    pub(super) row: adw::WrapBox,
    announced: RefCell<String>,
    entry: gtk::Entry,
    citation: gtk::Label,
    quotation: gtk::Button,
    secondary: gtk::Stack,
    turn: Cell<u64>,
    revision: RefCell<Option<String>>,
    pub(super) formatting: Cell<bool>,
    asking: Cell<bool>,
    typed: Cell<bool>,
    filling: Cell<bool>,
    since: gtk::Button,
}

impl Pages {
    pub(super) fn new(cite: &gtk::Button) -> Self {
        let label = word("reader-printed-page");
        // GTK counts average letters, so a hint of wide ones needs a little more.
        let hint = label.chars().count() as i32 + 3;
        let entry = gtk::Entry::builder()
            .placeholder_text(&label)
            .max_length(128)
            .width_chars(hint)
            .max_width_chars(hint.max(16))
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(&label)]);
        let since = gtk::Button::builder()
            .css_classes(["flat"])
            .tooltip_text(word("preview-since-cited"))
            .build();
        let quotation = gtk::Button::with_label(&word("preview-copy-with-citation"));
        quotation.add_css_class("flat");
        let secondary = gtk::Stack::new();
        secondary.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("empty"));
        secondary.add_named(&quotation, Some("quote"));
        secondary.add_named(&since, Some("through"));
        let citation = gtk::Label::builder()
            .selectable(true)
            .width_chars(26)
            .max_width_chars(26)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let row = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_TIGHT)
            .wrap_policy(adw::WrapPolicy::Natural)
            .margin_start(design::GAP_SECTION)
            .margin_end(design::GAP_SECTION)
            .height_request(52)
            .visible(false)
            .build();
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        controls.set_valign(gtk::Align::Center);
        controls.append(&secondary);
        let label = gtk::Label::new(Some(&word("locator-page")));
        label.set_hexpand(true);
        label.set_xalign(1.0);
        controls.append(&label);
        controls.append(&entry);
        controls.append(cite);
        row.append(&citation);
        row.append(&controls);
        Self {
            row,
            citation,
            announced: RefCell::default(),
            secondary,
            quotation,
            turn: Cell::default(),
            revision: RefCell::default(),
            formatting: Cell::default(),
            asking: Cell::default(),
            typed: Cell::default(),
            filling: Cell::default(),
            entry,
            since,
        }
    }
}

impl Reader {
    pub(super) fn restore_fields(self: &Rc<Self>, old: &Reader) {
        if old.pages_field.typed.get()
            && old
                .screen
                .borrow()
                .as_ref()
                .is_some_and(|s| s.selection.is_none() && s.submit == Action::Cite)
        {
            let entry = &self.pages_field.entry;
            entry.set_text(&old.pages_field.entry.text());
            entry.set_position(old.pages_field.entry.position());
        }
        if old.find_bar.is_visible() {
            self.start_query(&old.find.text());
        }
    }

    pub(super) fn setup_pages(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_changed(move |entry| {
            if let Some(reader) = weak.upgrade()
                && !reader.pages_field.filling.get()
            {
                reader.pages_field.typed.set(true);
                reader.control(|screen| Input::Field {
                    screen,
                    text: entry.text().into(),
                });
            }
        });
        self.connect(self.pages_field.quotation.clone(), |reader| {
            reader.act(Action::CopyWithCitation)
        });
        self.connect(self.pages_field.since.clone(), |reader| reader.act(Action::CiteThrough));
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(reader) = weak.upgrade() {
                reader.dismiss_pages();
            }
        });
        self.pages_field.entry.add_controller(focus);
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_activate(move |_| {
            if let Some(reader) = weak.upgrade() {
                reader.submit();
            }
        });
    }

    pub(super) fn editing_page(&self) -> bool {
        self.pages_field
            .entry
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    pub(super) fn page_meta(&self) -> Option<PageMeta> {
        let flow = self.flow.borrow();
        let meta = flow.loaded.get(&self.place.get().page)?.meta.borrow().clone();
        Some(meta)
    }

    pub(super) fn field_matches(&self, screen: &Screen) -> bool {
        self.pages_field.entry.text() == screen.field
    }

    pub(super) fn draw_field(self: &Rc<Self>, screen: &Screen, old: Option<&Screen>) {
        let field = &self.pages_field;
        if old.is_some_and(|s| {
            s.place.page != screen.place.page || s.selection != screen.selection || s.submit != screen.submit
        }) {
            field.typed.set(false);
        }
        field.entry.set_editable(screen.can_cite);
        if !self.field_matches(screen) {
            field.filling.set(true);
            field.entry.set_text(&screen.field);
            field.filling.set(false);
        }
        field.secondary.set_visible_child_name(if screen.quote {
            "quote"
        } else if screen.through.is_some() {
            "through"
        } else {
            "empty"
        });
        field.quotation.set_sensitive(self.offers(Action::CopyWithCitation));
        if let Some(title) = &screen.through {
            field.since.set_label(title);
            field.since.set_sensitive(self.offers(Action::CiteThrough));
            field
                .since
                .update_property(&[gtk::accessible::Property::Description(&word("preview-since-cited"))]);
        }
        if old.is_none_or(|s| {
            s.number != screen.number
                || s.can_cite != screen.can_cite
                || s.field != screen.field
                || s.submit != screen.submit
                || s.selection != screen.selection
        }) || (!field.formatting.get() && field.revision.borrow().is_none() && !field.asking.get())
        {
            self.refresh_citation();
        }
    }

    pub(super) fn invalidate_citation(&self) {
        let field = &self.pages_field;
        field.turn.set(field.turn.get() + 1);
        field.formatting.set(false);
        field.asking.set(false);
        field.revision.take();
        self.cite.set_sensitive(false);
        field.citation.set_text("");
    }

    pub(super) fn refresh_citation(self: &Rc<Self>) {
        let Some(screen) = self.ready() else { return };
        if self.acting.get() {
            return;
        }
        self.invalidate_citation();
        let field = &self.pages_field;
        if !screen.can_cite {
            return;
        }
        if self.link.get_visible() || screen.submit == Action::Resume {
            self.cite.set_label(&word("preview-cite"));
            self.cite.set_sensitive(true);
            if self.link.get_visible() {
                field.citation.set_text(&word("preview-unlinked"));
            }
            return;
        }
        let Some(mut params) = self.request(Action::Cite) else {
            return;
        };
        params.preview = Some(true);
        let Some(drawn) = self.drawn() else { return };
        field.formatting.set(true);
        let turn = field.turn.get();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if let Some(reader) = weak.upgrade()
                && reader.current(drawn)
                && reader.pages_field.turn.get() == turn
                && reader.pages_field.formatting.get()
            {
                reader.pages_field.citation.set_text(&word("preview-loading"));
            }
        });
        let reader = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(std::time::Duration::from_millis(80)).await;
            let field = &reader.pages_field;
            let current = || reader.current(drawn) && field.turn.get() == turn;
            let result = reader.client.request_preview_act(&params, current).await;
            if !current() {
                return;
            }
            field.formatting.set(false);
            // The first citation of a PDF can establish its printed numbers.
            // The page field then has to say the same as the citation.
            let mut renumbered = false;
            let mut relabel = |pages: Vec<_>| {
                renumbered = !pages.is_empty();
                reader.relabel(pages);
            };
            match result {
                Ok(Reply::Citation {
                    text,
                    label,
                    revision,
                    relabeled,
                }) => {
                    relabel(relabeled);
                    reader.proposal(text, label, revision);
                }
                Ok(Reply::Effect {
                    value: Effect::Page { problem },
                    relabeled,
                }) => {
                    relabel(relabeled);
                    field.asking.set(true);
                    field.citation.set_text(&problem);
                    reader.cite.set_sensitive(true);
                }
                other => {
                    reader.deferred.take();
                    field.citation.set_text(&match other {
                        Ok(Reply::Failure { message, .. }) => message,
                        _ => word("picker-native-request-failed"),
                    });
                }
            }
            if renumbered {
                return reader.input(Input::Show {});
            }
            reader.run_deferred();
        });
    }

    pub(super) fn proposal(&self, text: String, label: String, revision: String) {
        let field = &self.pages_field;
        field.citation.set_text(&text);
        if *field.announced.borrow() != text {
            field.citation.announce(&text, gtk::AccessibleAnnouncementPriority::Low);
            field.announced.replace(text);
        }
        field.revision.replace(Some(revision));
        self.cite.set_label(&label);
        self.cite.set_sensitive(true);
    }

    pub(super) fn confirm_copy(self: &Rc<Self>) {
        let copied = word("preview-copied");
        let Some(label) = self.cite.label().filter(|label| label.as_str() != copied) else {
            return;
        };
        self.cite.set_width_request(self.cite.width());
        self.cite.set_label(&copied);
        self.cite.announce(&copied, gtk::AccessibleAnnouncementPriority::Medium);
        let button = self.cite.downgrade();
        let reader = Rc::downgrade(self);
        let drawn = self.drawn();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if let Some(button) = button.upgrade() {
                if reader.upgrade().is_some_and(|r| r.drawn() == drawn)
                    && button.label().as_deref() == Some(copied.as_str())
                {
                    button.set_label(&label);
                }
                button.set_width_request(-1);
            }
        });
    }

    pub(super) fn citation_revision(&self) -> Option<Option<String>> {
        let field = &self.pages_field;
        if field.formatting.get() {
            self.deferred.set(Some((Action::Cite, false)));
            return None;
        }
        if field.asking.get() {
            return Some(None);
        }
        field.revision.borrow().clone().map(Some)
    }

    pub(super) fn submit(self: &Rc<Self>) {
        let Some(screen) = self.screen.borrow().clone() else {
            return;
        };
        if self.editing.get() == Some(screen.number) && self.editing_page() {
            self.deferred.set(Some((screen.submit, false)));
        } else if screen.can_cite || self.selecting.get() {
            self.act(screen.submit);
        }
    }

    pub(super) fn dismiss_pages(self: &Rc<Self>) -> bool {
        if self.acting.get()
            || (self.changing.get() && self.editing.get().is_none())
            || !self
                .screen
                .borrow()
                .as_ref()
                .is_some_and(|s| s.submit == Action::Resume)
        {
            return false;
        }
        self.control(|screen| Input::Dismiss { screen });
        true
    }

    pub(super) fn ask_pages(&self, problem: &str) {
        self.say(problem);
        self.pages_field.entry.grab_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::{Fingerprint, preview::PreviewDocument};
    use serde_json::json;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn return_during_an_edit_uses_the_drawn_proposal_once() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.Reader")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let actions = Rc::new(RefCell::new(Vec::new()));
        let calls = actions.clone();
        let field = Rc::new(RefCell::new(String::from("20")));
        let place = PreviewPlace { page: 1, y: 0 };
        let client = Client::new(
            None,
            || true,
            move |method, params| {
                let reply = match method {
                    "preview/open" => {
                        let identity = Fingerprint::of_bytes(b"Invented PDF");
                        Reply::Open {
                            value: Box::new(PreviewDocument {
                                doc: 4,
                                identity: identity.clone(),
                                handle_key: identity.clone(),
                                title: "Tides".into(),
                                authors: None,
                                year: None,
                                reference: None,
                                link_label: None,
                                pages: 1,
                                first: None,
                                choose: None,
                                passage: None,
                                anchor: PreviewAnchor {
                                    revision: identity,
                                    place,
                                    hit: None,
                                    quote: None,
                                },
                                peek_open_label: None,
                            }),
                        }
                    }
                    "preview/place" => {
                        if let Some(text) = params["input"]["text"].as_str() {
                            assert_eq!(params["input"]["screen"], 7);
                            field.replace(text.into());
                        }
                        Reply::Screen {
                            value: Box::new(Screen {
                                doc: 4,
                                number: 7,
                                place,
                                back: false,
                                forward: false,
                                zoom: None,
                                search: 0,
                                more: None,
                                active: None,
                                matches: String::new(),
                                has_hits: false,
                                scans: None,
                                show_matches: false,
                                review: false,
                                selection: None,
                                buttons: vec![],
                                can_cite: true,
                                quote: false,
                                through: None,
                                field: field.borrow().clone(),
                                submit: Action::Cite,
                                reader: None,
                            }),
                        }
                    }
                    "preview/act" if params["preview"] == true => Reply::Citation {
                        label: "Cite".into(),
                        revision: format!("shown-{}", field.borrow()),
                        text: field.borrow().clone(),
                        relabeled: vec![],
                    },
                    "preview/act" => {
                        calls.borrow_mut().push(params);
                        Reply::Effect {
                            value: Effect::None {},
                            relabeled: vec![],
                        }
                    }
                    _ => Reply::Empty {},
                };
                Box::pin(async move { Ok((reply, tokio::sync::broadcast::channel(1).1)) })
            },
        );
        let context = glib::MainContext::default();
        context.block_on(async {
            open(
                &app,
                client,
                PreviewTargetRequest::Quote {
                    offer: "example".into(),
                },
                None,
                Location::default(),
                |_| unreachable!(),
            )
            .await
            .unwrap();
            let reader = find_reader(|r| r.doc.get() == Some(4)).unwrap();
            let entry = &reader.pages_field.entry;
            entry.grab_focus();
            reader.show();
            entry.set_text("312");
            entry.set_position(1);
            entry.emit_activate();
            glib::future_with_timeout(std::time::Duration::from_secs(3), async {
                while actions.borrow().is_empty() || reader.acting.get() {
                    glib::timeout_future(std::time::Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert!(reader.editing_page());
            assert_eq!(entry.text().as_str(), "312");
            assert_eq!(entry.position(), 1);
            let actions = actions.borrow();
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0]["revision"], json!("shown-312"));
            assert_eq!(actions[0]["screen"], 7);
            assert_eq!(actions[0]["page"], 1);
            assert!(actions[0].get("pages").is_none());
            reader.window.upgrade().unwrap().close();
        });
    }
}
