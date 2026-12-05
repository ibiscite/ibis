use crate::{engine::Process, word};
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{SettingsAiChangeRequest, SettingsAiResult};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) struct AiApps {
    pub(super) header: adw::ActionRow,
    group: adw::PreferencesGroup,
    refresh: gtk::Button,
    rows: RefCell<Vec<adw::ActionRow>>,
    busy: Cell<bool>,
}

impl AiApps {
    pub(super) fn new(header: adw::ActionRow, group: &adw::PreferencesGroup) -> Rc<Self> {
        let refresh = button(&word("ai-apps-refresh"));
        header.add_suffix(&refresh);
        header.set_activatable_widget(Some(&refresh));
        let pane = Rc::new(Self {
            header,
            group: group.clone(),
            refresh,
            rows: RefCell::default(),
            busy: Cell::new(false),
        });
        let listener = Rc::downgrade(&pane);
        pane.refresh.connect_clicked(move |_| {
            if let Some(pane) = listener.upgrade() {
                pane.send(None);
            }
        });
        let listener = Rc::downgrade(&pane);
        pane.header.connect_map(move |_| {
            if let Some(pane) = listener.upgrade() {
                pane.send(None);
            }
        });
        pane
    }

    fn send(self: &Rc<Self>, request: Option<SettingsAiChangeRequest>) {
        if self.busy.replace(true) {
            return;
        }
        self.refresh.set_sensitive(false);
        self.header.set_subtitle(&word("ai-apps-checking"));
        for row in self.rows.borrow().iter() {
            row.set_sensitive(false);
        }
        let pane = Rc::downgrade(self);
        let changing = request.is_some();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let call = |request: Option<&SettingsAiChangeRequest>| {
                    let (_relay, mut stream) = Process::start()?;
                    stream.ai_settings(request)
                };
                match call(request.as_ref()) {
                    Ok(result) => (Some(result), false),
                    Err(_) if changing => (call(None).ok(), true),
                    Err(_) => (None, true),
                }
            })
            .await;
            if let Some(pane) = pane.upgrade() {
                let (result, failed) = result.unwrap_or((None, true));
                let problem = failed.then(|| {
                    word(if changing {
                        "ai-apps-change-failed"
                    } else {
                        "ai-apps-read-failed"
                    })
                });
                pane.show(result, problem);
            }
        });
    }

    fn show(self: &Rc<Self>, result: Option<SettingsAiResult>, problem: Option<String>) {
        self.busy.set(false);
        self.refresh.set_sensitive(true);
        for row in self.rows.take() {
            self.group.remove(&row);
        }
        let status = problem.or_else(|| result.as_ref()?.outcome.clone());
        self.header
            .set_subtitle(&status.unwrap_or_else(|| word("ai-apps-description")));
        let Some(result) = result else { return };
        if result.apps.is_empty() {
            self.add(&row(&word("ai-apps-empty"), ""));
        }
        for app in result.apps {
            let subtitle = match app.preview {
                Some(preview) => format!("{}\n{preview}", app.status),
                None => app.status,
            };
            let row = row(&app.name, &subtitle);
            if let Some(action) = app.action {
                let press = button(&action.label);
                let listener = Rc::downgrade(self);
                press.connect_clicked(move |_| {
                    if let Some(pane) = listener.upgrade() {
                        pane.send(Some(action.request.clone()));
                    }
                });
                row.add_suffix(&press);
                row.set_activatable_widget(Some(&press));
            }
            self.add(&row);
        }
        let label = word("ai-apps-copy");
        let press = button(&label);
        let row = row(
            &word("ai-apps-manual-setup"),
            &word(if result.setup.is_some() {
                "ai-apps-setup-description"
            } else {
                "ai-apps-setup-unavailable"
            }),
        );
        if let Some(setup) = result.setup {
            press.connect_clicked(move |button| {
                button.clipboard().set_text(&setup);
                button.set_label(&word("ai-apps-copied"));
            });
        } else {
            press.set_sensitive(false);
        }
        row.add_suffix(&press);
        row.set_activatable_widget(Some(&press));
        self.add(&row);
    }

    fn add(&self, row: &adw::ActionRow) {
        self.group.add(row);
        self.rows.borrow_mut().push(row.clone());
    }
}

fn row(title: &str, subtitle: &str) -> adw::ActionRow {
    adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .use_markup(false)
        .build()
}

fn button(label: &str) -> gtk::Button {
    gtk::Button::builder().label(label).valign(gtk::Align::Center).build()
}
