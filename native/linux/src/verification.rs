//! Check the clipboard snapshot, show the engine's findings and copy only on request.
use super::{engine, joined, word, word_with};
use adw::prelude::*;
use gtk::{gdk, glib};
use ibis_core::contract::system_actions::{CitationReview, CitationReviewStatus, SystemReferenceChange};
use ibis_engine::Verification;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};

pub fn show(parent: &gtk::Widget, file: Option<String>) {
    let clipboard = parent.clipboard();
    let spinner = adw::Spinner::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&spinner));
    let dialog = adw::Dialog::builder()
        .title(word("verify-command"))
        .content_width(560)
        .content_height(480)
        .child(&view)
        .build();
    dialog.present(Some(parent));
    let dialog = dialog.downgrade();
    glib::spawn_future_local(async move {
        let text = clipboard
            .read_text_future()
            .await
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_string();
        let request = (file.clone(), text.clone());
        let answer = engine::system_call(move |stream| stream.verify_citations(request.0, request.1)).await;
        let Some(dialog) = dialog.upgrade() else { return };
        match answer {
            Ok(review) if !review.rows.is_empty() => {
                let copy = gtk::Button::builder()
                    .label(word("verify-copy-original"))
                    .css_classes(["suggested-action"])
                    .build();
                let bottom = gtk::ActionBar::new();
                bottom.pack_end(&copy);
                view.add_bottom_bar(&bottom);
                dialog.set_default_widget(Some(&copy));
                let state = Rc::new(Review {
                    review,
                    file,
                    text,
                    copy,
                    clipboard,
                    fixed: RefCell::default(),
                    added: RefCell::default(),
                    adding: Cell::default(),
                    rows: RefCell::default(),
                    group: adw::PreferencesGroup::new(),
                });
                let page = adw::PreferencesPage::new();
                page.add(&state.group);
                view.set_content(Some(&page));
                state.copy.connect_clicked(glib::clone!(
                    #[weak]
                    state,
                    move |_| state.copy_text()
                ));
                state.build_rows();
                dialog.connect_closed(move |_| drop(Rc::clone(&state)));
            }
            other => {
                let title = match other {
                    Ok(review) => review.message.unwrap_or(review.report),
                    Err(message) => message,
                };
                view.set_content(Some(&adw::StatusPage::builder().title(title).build()));
            }
        }
    });
}

type Finding = (adw::ActionRow, gtk::Image, Option<gtk::Button>);

struct Review {
    review: CitationReview,
    file: Option<String>,
    text: String,
    clipboard: gdk::Clipboard,
    fixed: RefCell<BTreeSet<usize>>,
    added: RefCell<BTreeSet<String>>,
    adding: Cell<bool>,
    rows: RefCell<Vec<Finding>>,
    group: adw::PreferencesGroup,
    copy: gtk::Button,
}

impl Review {
    fn corrected(&self) -> Option<(String, usize)> {
        Verification::corrected_text(
            &self.text,
            self.fixed
                .borrow()
                .iter()
                .flat_map(|&index| &self.review.rows[index].fix),
        )
    }

    fn copy_text(&self) {
        if let Some((text, _)) = self.corrected()
            && self
                .clipboard
                .set_content(Some(&gdk::ContentProvider::for_value(&text.to_value())))
                .is_ok()
        {
            self.copy.set_label(&word("verify-copied"));
        } else {
            self.group.set_description(Some(&word("picker-native-request-failed")));
        }
    }

    fn build_rows(self: &Rc<Self>) {
        for (index, finding) in self.review.rows.iter().enumerate() {
            let row = adw::ActionRow::builder()
                .use_markup(false)
                .title(&finding.citation)
                .build();
            let icon = match finding.status {
                CitationReviewStatus::InLibrary => "object-select-symbolic",
                CitationReviewStatus::Mismatch => "dialog-warning-symbolic",
                CitationReviewStatus::FoundOnline => "web-browser-symbolic",
                CitationReviewStatus::NotFound => "dialog-question-symbolic",
            };
            let mark = gtk::Image::from_icon_name(icon);
            row.add_prefix(&mark);
            if !finding.fix.is_empty() {
                let fix = gtk::Button::builder()
                    .label(word("verify-fix"))
                    .valign(gtk::Align::Center)
                    .build();
                fix.connect_clicked(glib::clone!(
                    #[weak(rename_to = state)]
                    self,
                    move |button| {
                        state.fixed.borrow_mut().insert(index);
                        let Some((_, count)) = state.corrected() else {
                            state.fixed.borrow_mut().remove(&index);
                            state.group.set_description(Some(&word("picker-native-request-failed")));
                            return;
                        };
                        state
                            .copy
                            .set_label(&word_with("verify-copy-corrected", &[("count", &count.to_string())]));
                        button.set_visible(false);
                        state.update(None);
                        state.copy.grab_focus();
                    }
                ));
                row.add_suffix(&fix);
            }
            let add = finding.identifier.clone().map(|identifier| {
                let add = gtk::Button::builder()
                    .label(word("verify-add"))
                    .valign(gtk::Align::Center)
                    .build();
                add.connect_clicked(glib::clone!(
                    #[weak(rename_to = state)]
                    self,
                    move |_| state.add(identifier.clone())
                ));
                row.add_suffix(&add);
                add
            });
            self.group.add(&row);
            self.rows.borrow_mut().push((row, mark, add));
        }
        self.update(None);
    }

    fn update(&self, error: Option<&str>) {
        self.group.set_description(error.or(self.review.message.as_deref()));
        for (index, (row, mark, add)) in self.rows.borrow().iter().enumerate() {
            let finding = &self.review.rows[index];
            let fixed = self.fixed.borrow().contains(&index);
            let added = finding
                .identifier
                .as_ref()
                .is_some_and(|id| self.added.borrow().contains(id));
            let subtitle = if fixed {
                word("verify-fixed")
            } else if added {
                word("verify-added")
            } else {
                joined([&finding.label, &finding.detail], " · ")
            };
            row.set_subtitle(&subtitle);
            if added || fixed {
                mark.set_icon_name(Some("object-select-symbolic"));
            }
            if let Some(button) = add {
                button.set_visible(!added);
                button.set_sensitive(!self.adding.get() && self.review.library.is_some());
            }
        }
    }

    fn add(self: &Rc<Self>, identifier: String) {
        let Some(library) = self.review.library.clone() else {
            return;
        };
        if self.adding.replace(true) {
            return;
        }
        self.update(None);
        let change = SystemReferenceChange::AddVerifiedCitation {
            file: self.file.clone(),
            library,
            identifier: identifier.clone(),
        };
        let state = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = engine::system_call(move |stream| stream.change_reference(&change)).await;
            let Some(state) = state.upgrade() else { return };
            if result.is_ok() {
                state.added.borrow_mut().insert(identifier);
            }
            state.adding.set(false);
            state.update(result.err().as_deref());
        });
    }
}
