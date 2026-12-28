//! A review always refers to the clipboard snapshot taken when the dialog opened.
use super::{engine, picker::rows::joined, word};
use adw::prelude::*;
use gtk::{gdk, glib};
use ibis_core::contract::picker::PickerActionId;
use ibis_core::contract::system_actions::{CitationReview, CitationReviewStatus, SystemAction, SystemReferenceChange};
use std::{cell::RefCell, io, rc::Rc};

pub fn show(search: &gtk::Entry, file: Option<String>, command: PickerActionId) {
    let local_selection = command == PickerActionId::CheckCopiedCitation;
    let clipboard = search.clipboard();
    let spinner = adw::Spinner::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&spinner));
    let dialog = adw::Dialog::builder()
        .title(word(ibis_engine::keys::label_id(command)))
        .content_width(560)
        .content_height(480)
        .child(&view)
        .build();
    dialog.connect_closed(glib::clone!(
        #[weak]
        search,
        move |_| {
            search.grab_focus_without_selecting();
        }
    ));
    dialog.present(Some(search));
    let dialog = dialog.downgrade();
    glib::spawn_future_local(async move {
        let result = match clipboard.read_text_future().await {
            Ok(value) => {
                let text = value.unwrap_or_default().to_string();
                let source = file.clone();
                let action = if local_selection {
                    SystemAction::CheckCopiedCitation { text }
                } else {
                    SystemAction::VerifyCitations { text }
                };
                engine::system_call(move |stream| stream.citation_review(source, action)).await
            }
            Err(_) => Err(word("picker-native-request-failed")),
        };
        let Some(dialog) = dialog.upgrade() else { return };
        let message = match result {
            Ok(review) if !review.rows.is_empty() => {
                Review::present(&dialog, &view, file, clipboard, review, local_selection);
                return;
            }
            Ok(review) => review.message.unwrap_or(review.report),
            Err(message) => message,
        };
        view.set_content(Some(&adw::StatusPage::builder().title(message).build()));
    });
}

struct Finding {
    row: adw::ActionRow,
    mark: gtk::Image,
    fix: gtk::Button,
    add: gtk::Button,
}

struct Review {
    file: Option<String>,
    original: String,
    review: RefCell<CitationReview>,
    group: adw::PreferencesGroup,
    rows: Vec<Finding>,
    copy: gtk::Button,
}

impl Review {
    fn present(
        dialog: &adw::Dialog,
        view: &adw::ToolbarView,
        file: Option<String>,
        clipboard: gdk::Clipboard,
        review: CitationReview,
        local_selection: bool,
    ) {
        let group = adw::PreferencesGroup::new();
        let page = adw::PreferencesPage::new();
        page.add(&group);
        view.set_content(Some(&page));
        let copy = gtk::Button::builder()
            .label(&review.copy.label)
            .css_classes(["suggested-action"])
            .build();
        if !local_selection {
            let bottom = gtk::ActionBar::new();
            bottom.pack_end(&copy);
            view.add_bottom_bar(&bottom);
            dialog.set_default_widget(Some(&copy));
        }
        let rows = review
            .rows
            .iter()
            .map(|finding| {
                let row = adw::ActionRow::builder()
                    .use_markup(false)
                    .title(&finding.citation)
                    .build();
                let mark = gtk::Image::new();
                row.add_prefix(&mark);
                let button = |id| {
                    let button = gtk::Button::builder()
                        .label(word(id))
                        .valign(gtk::Align::Center)
                        .build();
                    row.add_suffix(&button);
                    button
                };
                let fix = button("verify-fix");
                let add = button("verify-add");
                group.add(&row);
                Finding { row, mark, fix, add }
            })
            .collect();
        let state = Rc::new(Self {
            file,
            original: review.copy.text.clone(),
            review: RefCell::new(review),
            group,
            rows,
            copy,
        });
        for (index, finding) in state.rows.iter().enumerate() {
            finding.fix.connect_clicked(glib::clone!(
                #[weak]
                state,
                move |_| {
                    let action = SystemAction::FixCitation {
                        index,
                        review: Box::new(state.review.borrow().clone()),
                        text: state.original.clone(),
                    };
                    state.run(move |stream| stream.citation_review(None, action));
                }
            ));
            finding.add.connect_clicked(glib::clone!(
                #[weak]
                state,
                move |_| {
                    let change = SystemReferenceChange::AddVerifiedCitation {
                        index,
                        file: state.file.clone(),
                        language: ibis_engine::catalogue::language(),
                        review: Box::new(state.review.borrow().clone()),
                    };
                    state.run(move |stream| {
                        stream
                            .change_reference(&change)?
                            .review
                            .ok_or_else(|| io::ErrorKind::InvalidData.into())
                    });
                }
            ));
        }
        state.copy.connect_clicked(glib::clone!(
            #[weak]
            state,
            move |button| {
                let review = state.review.borrow();
                let content = gdk::ContentProvider::for_value(&review.copy.text.to_value());
                if clipboard.set_content(Some(&content)).is_ok() {
                    button.set_label(&word("verify-copied"));
                    state.group.set_description(review.message.as_deref());
                } else {
                    button.set_label(&review.copy.label);
                    state.group.set_description(Some(&word("picker-native-request-failed")));
                }
            }
        ));
        state.update(None);
        // The dialog owns the state. Signals on its children hold only weak references.
        dialog.connect_closed(move |_| drop(Rc::clone(&state)));
    }

    fn run(self: &Rc<Self>, request: impl FnOnce(&mut engine::Stream) -> io::Result<CitationReview> + Send + 'static) {
        self.group.set_sensitive(false);
        self.copy.set_sensitive(false);
        let state = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = engine::system_call(request).await;
            let Some(state) = state.upgrade() else { return };
            state.group.set_sensitive(true);
            state.copy.set_sensitive(true);
            match result {
                Ok(review) => {
                    if review.copy.count != state.review.borrow().copy.count {
                        state.copy.set_label(&review.copy.label);
                    }
                    state.review.replace(review);
                    state.update(None);
                    state.copy.grab_focus();
                }
                Err(error) => state.update(Some(&error)),
            }
        });
    }

    fn update(&self, error: Option<&str>) {
        let review = self.review.borrow();
        self.group.set_description(error.or(review.message.as_deref()));
        for (widgets, row) in self.rows.iter().zip(&review.rows) {
            let icon = match row.status {
                _ if row.fixed => "object-select-symbolic",
                CitationReviewStatus::InLibrary => "object-select-symbolic",
                CitationReviewStatus::Mismatch => "dialog-warning-symbolic",
                CitationReviewStatus::FoundOnline => "web-browser-symbolic",
                CitationReviewStatus::NotFound => "dialog-question-symbolic",
            };
            widgets.mark.set_icon_name(Some(icon));
            widgets.row.set_subtitle(&joined([&row.label, &row.detail], " · "));
            widgets.fix.set_visible(!row.fixed && !row.fix.is_empty());
            widgets.add.set_visible(row.identifier.is_some());
            widgets.add.set_sensitive(review.library.is_some());
        }
    }
}
