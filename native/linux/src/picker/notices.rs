//! The picker's message line, its buttons and what it asks to review.

use super::*;
use ibis_core::contract::picker::PickerProblemKind;

impl Picker {
    pub(crate) fn review_addition(
        self: &Rc<Self>,
        review: &PickerAdditionReview,
        cites: Option<&str>,
        save_on_return: bool,
    ) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if self.reviewing_addition.replace(true) {
            return;
        }
        let attachment = review
            .attachment
            .as_ref()
            .map(|name| format!("{} · {name}", review.attachment_label));
        // Zotero has a name and no path.
        let in_file = review.target.contains('/');
        // A path is too long for a heading, so the file's name stands there.
        let path = std::path::Path::new(&review.target);
        let name = path.file_name().map(|name| name.to_string_lossy());
        let body: Vec<_> = [in_file.then(|| review.target.clone()), attachment]
            .into_iter()
            .flatten()
            .collect();
        let dialog = adw::AlertDialog::new(Some(name.as_deref().unwrap_or(&review.target)), Some(&body.join("\n")));
        let text = gtk::Label::builder()
            .label(review.contents.trim())
            .selectable(true)
            .wrap(true)
            .xalign(0.0)
            .build();
        if in_file {
            text.add_css_class("monospace");
        }
        let contents = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        contents.append(
            &gtk::ScrolledWindow::builder()
                .min_content_height(96)
                .max_content_height(240)
                .propagate_natural_height(true)
                .child(&text)
                .build(),
        );
        // The dialog covers the shelf, so what goes out with it stands here too.
        if let Some(cites) = cites.filter(|_| review.cite_label.is_some()) {
            contents.append(
                &gtk::Label::builder()
                    .label(cites)
                    .wrap(true)
                    .css_classes(["heading"])
                    .build(),
            );
        }
        dialog.set_extra_child(Some(&contents));
        dialog.add_responses(&[("cancel", &review.cancel_label), ("save", &review.save_label)]);
        if let Some(cite) = &review.cite_label {
            dialog.add_response("cite", cite);
        }
        dialog.set_close_response("cancel");
        dialog.set_prefer_wide_layout(true);
        if save_on_return {
            let main = if review.cite_label.is_some() { "cite" } else { "save" };
            dialog.set_default_response(Some(main));
            dialog.set_response_appearance(main, adw::ResponseAppearance::Suggested);
        }
        // The Return that started the lookup can still be down. It answers nothing here until it is let go.
        let held = Rc::new(Cell::new(self.held_key.get()));
        let keys = gtk::EventControllerKey::builder()
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        keys.connect_key_pressed(glib::clone!(
            #[strong]
            held,
            move |_, _, code, _| {
                if held.get() == Some(code) {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        keys.connect_key_released(move |_, _, code, _| {
            if held.get() == Some(code) {
                held.set(None);
            }
        });
        dialog.add_controller(keys);
        let shown = self.revision.get();
        let confirm = review.confirm.clone();
        let picker = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if let Some(picker) = picker.upgrade() {
                picker.reviewing_addition.set(false);
                if response == "cite" {
                    // The press Return sends: the engine saves, then hands back the citation.
                    return picker.press_on(shown, None, DeliveryVariant::Primary, true);
                }
                let intent = if response == "save" {
                    PickerIntent::ConfirmLookup {
                        confirm: confirm.clone(),
                    }
                } else {
                    PickerIntent::CancelLookupPreview
                };
                picker.enqueue(Input::Edit(intent));
            }
        });
        dialog.present(Some(&window));
    }

    /// Where what was found online can be saved. A message that offers one of them speaks for it.
    pub(super) fn show_places(self: &Rc<Self>, screen: &ibis_core::contract::picker::PickerScreen) {
        while let Some(button) = self.places.first_child() {
            self.places.remove(&button);
        }
        let asked = screen.notice.as_ref().and_then(|notice| notice.command);
        let addition = screen
            .addition
            .as_ref()
            .filter(|addition| addition.review.is_none() && addition.existing.is_none());
        for place in addition.iter().flat_map(|addition| &addition.destinations) {
            if asked == Some(place.id) {
                continue;
            }
            let button = gtk::Button::with_label(&place.label);
            let (picker, command) = (Rc::downgrade(self), place.id);
            button.connect_clicked(move |_| {
                if let Some(picker) = picker.upgrade() {
                    picker.run_command(command);
                }
            });
            self.places.append(&button);
        }
        self.places.set_visible(self.places.first_child().is_some());
    }

    /// A notice's fix, when it names a command this picker runs, and Dismiss when the engine allows it.
    pub(super) fn show_notice_controls(&self, notice: Option<&PickerNotice>) {
        let icon = match notice {
            Some(n) if matches!(n.kind, PickerNoticeKind::Tip) => Some("dialog-information-symbolic"),
            Some(n)
                if n.status
                    .as_ref()
                    .is_some_and(|s| s.cause == PickerProblemKind::LibraryWarnings) =>
            {
                Some("view-list-symbolic")
            }
            _ => None,
        };
        self.notice_icon.set_icon_name(icon);
        self.notice_icon.set_visible(icon.is_some());
        let fix = notice
            .filter(|notice| notice.assistant_output.is_some() || notice.command.is_some())
            .map(|notice| {
                notice.action_label.clone().unwrap_or_else(|| {
                    notice
                        .command
                        .map(|command| word(ibis_engine::keys::label_id(command)))
                        .unwrap_or_default()
                })
            })
            .filter(|label| !label.is_empty());
        self.notice_fix.set_visible(fix.is_some());
        if let Some(label) = fix {
            self.notice_fix.set_label(&label);
        }
        let dismissible = notice.is_some_and(|notice| {
            notice.dismissible
                && (notice.prompt.is_some()
                    || notice.assistant_output.is_some()
                    || matches!(notice.kind, PickerNoticeKind::OnlineResult))
        });
        self.notice_dismiss.set_visible(dismissible);
        let copies = notice.and_then(|notice| notice.copies.as_ref());
        if self.notice.borrow().as_ref().and_then(|old| old.copies.as_ref()) != copies {
            while let Some(child) = self.copy_links.first_child() {
                self.copy_links.remove(&child);
            }
            for link in copies.into_iter().flat_map(|copies| &copies.links) {
                let button = gtk::LinkButton::with_label(&link.url, &link.label);
                button.set_halign(gtk::Align::Start);
                if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                    label.set_wrap(true);
                    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                    label.set_xalign(0.0);
                }
                self.copy_links.append(&button);
            }
        }
        self.notice.replace(notice.cloned());
    }

    pub(super) fn cancel_notice_timer(&self) {
        if let Some(timer) = self.notice_timer.take() {
            timer.remove();
        }
    }

    pub(super) fn schedule_notice_refresh(self: &Rc<Self>, notice: Option<&PickerNotice>) {
        self.cancel_notice_timer();
        if let Some(ms) = notice.and_then(|notice| notice.remaining_ms)
            && self
                .status
                .root()
                .and_downcast::<gtk::Window>()
                .is_some_and(|window| window.is_visible())
        {
            let picker = Rc::downgrade(self);
            let timer = glib::timeout_add_local_once(Duration::from_millis(u64::from(ms).max(1)), move || {
                if let Some(picker) = picker.upgrade() {
                    picker.notice_timer.take();
                    picker.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
                }
            });
            self.notice_timer.replace(Some(timer));
        }
        self.notice_interaction();
    }

    pub(super) fn notice_interaction(self: &Rc<Self>) {
        let previous = self.notice_paused.get();
        let hovered = self.notice_hovered.get() || self.notice_focused.get();
        let paused = self
            .notice
            .borrow()
            .as_ref()
            .filter(|_| hovered)
            .filter(|notice| notice.remaining_ms.is_some() || previous == Some(notice.id))
            .map(|notice| notice.id);
        if self.notice_paused.replace(paused) != paused {
            let mut pending = self.pending.borrow_mut();
            for (id, paused) in previous
                .map(|id| (id, false))
                .into_iter()
                .chain(paused.map(|id| (id, true)))
            {
                pending.push_back(Input::Edit(PickerIntent::NoticeInteraction { id, paused }));
            }
            drop(pending);
            self.next();
        }
    }

    pub(super) fn answer_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if let Some(output) = notice.assistant_output {
            self.review_assistant_output(output, notice.action_label);
            return;
        }
        if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Answered,
            }));
        }
        match notice.command {
            // Answered above; running it again would answer twice.
            Some(PickerActionId::RespondToNotice) | None => {}
            // The Library hands the keyboard back to the same editor.
            Some(command @ PickerActionId::CheckLibrary) => return self.run_command(command),
            // Settings is the app's, not the picker's.
            Some(PickerActionId::Settings) => self.run_effect_command(PickerActionId::Settings),
            Some(command) => self.run_command(command),
        }
        self.search.grab_focus_without_selecting();
    }

    pub(super) fn dismiss_notice(self: &Rc<Self>) {
        let Some(notice) = self.notice.borrow().clone() else {
            return;
        };
        if let Some(output) = notice.assistant_output {
            self.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                id: output.id,
                decision: ibis_core::contract::picker::PickerOutputDecision::Reject,
                file: None,
            }));
        } else if matches!(notice.kind, PickerNoticeKind::OnlineResult) {
            self.enqueue(Input::Edit(PickerIntent::DismissOnlineResult));
        } else if let Some(prompt) = notice.prompt {
            self.enqueue(Input::Edit(PickerIntent::NoticeFeedback {
                opening: notice.opening,
                prompt,
                feedback: NoticeFeedback::Dismissed,
            }));
        }
        self.search.grab_focus_without_selecting();
    }

    fn review_assistant_output(
        self: &Rc<Self>,
        output: ibis_core::contract::picker::PickerAssistantOutput,
        label: Option<String>,
    ) {
        use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
        if output.kind == PickerOutputKind::Insert {
            self.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                id: output.id,
                decision: PickerOutputDecision::Review,
                file: None,
            }));
            return;
        }
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let save = gtk::FileDialog::builder()
            .modal(true)
            .title(label.unwrap_or_default())
            .initial_name("references.zip")
            .build();
        let picker = Rc::downgrade(self);
        let outside = Outside::new(self);
        save.save(Some(&window), gio::Cancellable::NONE, move |response| {
            drop(outside);
            if let Some(picker) = picker.upgrade()
                && let Some(file) = response.ok().and_then(crate::local_path)
            {
                picker.enqueue(Input::Edit(PickerIntent::AssistantOutput {
                    id: output.id,
                    decision: PickerOutputDecision::Review,
                    file: Some(file),
                }));
            }
        });
    }
}
