//! Only the system effects requested by the session. The news reader gives
//! this consumer one job at a time, including while a chooser is open.
use super::*;

impl Picker {
    pub(super) async fn task(self: &Rc<Self>, news: &PickerTaskNews) {
        if !self.tasks.borrow_mut().insert(news.id.clone()) {
            return;
        }
        let connection = self.process.borrow().as_ref().map(Process::id);
        let outcome = if Some(news.opening) != self.opening.get() {
            match news.task {
                PickerTask::Deliver { .. } => delivered(DeliveryEffect::Stopped {}),
                _ => PickerOutcome::Failed {},
            }
        } else {
            self.perform(&news.task, news.clipboard_guard).await
        };
        // A chooser may outlive the transport that requested it.
        if connection != self.process.borrow().as_ref().map(Process::id) {
            return;
        }
        self.send(Message::Done(PickerDone {
            id: news.id.clone(),
            outcome,
        }));
    }

    async fn perform(self: &Rc<Self>, task: &PickerTask, count: Option<u64>) -> PickerOutcome {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return PickerOutcome::Failed {};
        };
        let ok = match task {
            PickerTask::Close {} => {
                if !self.finish_practice(&window) {
                    self.step_aside(&window);
                }
                true
            }
            PickerTask::PracticeComplete { citation, items } => {
                let Some(view) = self
                    .welcome
                    .get()
                    .filter(|v| window.is_modal() && v.waiting_for_shortcut())
                else {
                    return PickerOutcome::Failed {};
                };
                let works = items
                    .iter()
                    .cloned()
                    .map(ibis_core::contract::CitationItem::new)
                    .collect();
                view.practice_landed(citation.clone(), works);
                self.finish_practice(&window)
            }
            PickerTask::Reload {} => {
                self.open(false, true);
                true
            }
            PickerTask::ResetPosition {} => {
                // A fresh surface lets the compositor place the same GTK tree again.
                window.set_visible(false);
                gtk::prelude::WidgetExt::unrealize(&window);
                window.present();
                self.search.grab_focus_without_selecting();
                true
            }
            PickerTask::Home { page } => {
                let action = match page.as_str() {
                    "library" => "app.ibis-window",
                    "added-by-ai" => "app.review-ai-additions",
                    _ => return PickerOutcome::Failed {},
                };
                self.step_aside(&window);
                self.search.activate_action(action, None).is_ok()
            }
            PickerTask::Help {} => {
                self.show_key_help(&window);
                true
            }
            PickerTask::ChooseLibrary {} => {
                self.open_chooser(false);
                true
            }
            PickerTask::Copy { text, html, rtf } => {
                let Some(count) = count else {
                    return PickerOutcome::Failed {};
                };
                self.copy(text, html.as_deref(), rtf.as_deref(), count).await
            }
            PickerTask::Deliver { delivery } => {
                let Some(count) = count else {
                    return delivered(DeliveryEffect::Stopped {});
                };
                return delivered(self.deliver(&window, delivery, count).await);
            }
            PickerTask::Open { uri, page } => open_link(uri, *page),
            PickerTask::Reveal { uri } => gtk::FileLauncher::new(Some(&gio::File::for_uri(uri)))
                .open_containing_folder_future(Some(&window))
                .await
                .is_ok(),
            PickerTask::Read { item, printed, words } => {
                self.open_preview(
                    item,
                    preview_window::Location {
                        printed: printed.clone(),
                        words: words.clone(),
                        ..Default::default()
                    },
                )
                .await
            }
            PickerTask::ChooseFile { title, extensions } => {
                let _outside = Outside::new(self);
                let dialog = gtk::FileDialog::builder().title(title).build();
                if !extensions.is_empty() {
                    let filter = gtk::FileFilter::new();
                    for ext in extensions {
                        filter.add_suffix(ext.trim_start_matches('.'));
                    }
                    let filters = gio::ListStore::new::<gtk::FileFilter>();
                    filters.append(&filter);
                    dialog.set_filters(Some(&filters));
                    dialog.set_default_filter(Some(&filter));
                }
                return chosen(dialog.open_future(Some(&window)).await);
            }
            PickerTask::SaveFile { title, name, replace } => {
                let _outside = Outside::new(self);
                let dialog = gtk::FileDialog::builder().title(title).initial_name(name).build();
                let result = dialog.save_future(Some(&window)).await;
                if !replace
                    && result
                        .as_ref()
                        .is_ok_and(|file| file.query_exists(gio::Cancellable::NONE))
                {
                    return PickerOutcome::Failed {};
                }
                return chosen(result);
            }
            PickerTask::Settings { page } => {
                if self.search.activate_action("app.settings", None).is_err() {
                    return PickerOutcome::Failed {};
                }
                let Some(view) = self.settings.get() else {
                    return PickerOutcome::Failed {};
                };
                if let Some(page) = page {
                    let Ok(id) = serde_json::from_value(serde_json::Value::String(page.clone())) else {
                        return PickerOutcome::Failed {};
                    };
                    view.open_page(id);
                }
                view.is_visible()
            }
            PickerTask::Permission {
                permission: PickerPermission::Paste,
            } => {
                let _outside = Outside::new(self);
                if !self.delivery.available() {
                    let (finish, answer) = tokio::sync::oneshot::channel();
                    self.delivery.ask(Some(&window), move |keyboard| {
                        let _ = finish.send(keyboard);
                    });
                    if let Ok(keyboard) = answer.await {
                        self.finish_paste_request(keyboard);
                    }
                }
                self.delivery.available()
            }
            PickerTask::Permission { .. }
            | PickerTask::Capture { .. }
            | PickerTask::CheckDocument {}
            | PickerTask::Chosen { .. }
            | PickerTask::Drag { .. } => false,
        };
        if ok {
            PickerOutcome::Done {}
        } else {
            PickerOutcome::Failed {}
        }
    }

    fn publish_copy(&self, content: &gdk::ContentProvider, count: u64) -> bool {
        let clipboard = self.search.clipboard();
        self.clipboard_changes.get() == count
            && !self.closed.get()
            && clipboard.set_content(Some(content)).is_ok()
            && clipboard.content().as_ref() == Some(content)
    }

    pub(super) async fn copy(&self, text: &str, html: Option<&str>, rtf: Option<&str>, count: u64) -> bool {
        if text.contains('\0') {
            return false;
        }
        let content = citation_content(text, html, rtf);
        if !self.publish_copy(&content, count) {
            return false;
        }
        let published = self.clipboard_changes.get();
        glib::timeout_future(Duration::ZERO).await;
        self.clipboard_changes.get() == published && self.search.clipboard().content() == Some(content)
    }

    async fn deliver(self: &Rc<Self>, window: &gtk::Window, grant: &PickerHandOver, before: u64) -> DeliveryEffect {
        let opening = self.opening.get();
        let current = || !self.closed.get() && self.opening.get() == opening && window.is_visible();
        let can_copy = || current() && self.clipboard_changes.get() == before;
        if !can_copy() {
            return DeliveryEffect::Stopped {};
        }
        // Linux has no Word automation. Never substitute an unrequested plain citation.
        if (grant.action != DeliveryAction::Copy && (grant.word.is_some() || grant.over.is_some()))
            || grant.before.is_some()
            || grant.action == DeliveryAction::SendToEditor
            || grant.text.contains('\0')
        {
            return DeliveryEffect::Stopped {};
        }
        if grant.action == DeliveryAction::Copy {
            return if self
                .copy(&grant.text, grant.html.as_deref(), grant.rtf.as_deref(), before)
                .await
            {
                DeliveryEffect::Copied { reason: None }
            } else {
                DeliveryEffect::WriteFailed {}
            };
        }
        if let Some(demo) = crate::demo_window::current() {
            self.step_aside(window);
            return if demo.insert(&grant.text, grant.html.as_deref(), self.scene.borrow().as_deref()) {
                DeliveryEffect::PasteSent {}
            } else {
                DeliveryEffect::WriteFailed {}
            };
        }
        let deadline = Instant::now() + Duration::from_millis(PASTE_DEADLINE_MS);
        let display = self.search.display();
        let clipboard = display.clipboard();
        let saved = if grant.give_back && self.delivery.enabled.get() {
            crate::give_back::Saved::capture(&clipboard, &self.delivery, &grant.text, deadline, can_copy).await
        } else {
            None
        };
        if !can_copy() {
            return DeliveryEffect::Stopped {};
        }
        let content = citation_content(&grant.text, grant.html.as_deref(), grant.rtf.as_deref());
        let publish = |provider: &gdk::ContentProvider| self.publish_copy(provider, before);
        let Some(content) = (match &saved {
            Some(saved) => saved.publish(&clipboard, content, publish),
            None => publish(&content).then_some(content),
        }) else {
            return DeliveryEffect::WriteFailed {};
        };
        let published = self.clipboard_changes.get();
        let keyboard = self.delivery.keyboard.borrow().clone();
        self.delivery.focus.handoff();
        self.step_aside(window);
        let pasted = if self.delivery.enabled.get() {
            self.delivery
                .focus
                .paste(&display, &content, keyboard.as_deref(), deadline, grant.reopen, || {
                    !window.is_visible()
                        && !self.closed.get()
                        && self.delivery.enabled.get()
                        && self.opening.get() == opening
                        && self.clipboard_changes.get() == published
                })
                .await
        } else {
            desktop_focus::Paste::Refused(CopyReason::PasteUnavailable)
        };
        let effect = match pasted {
            desktop_focus::Paste::Sent => {
                if let Some(saved) = saved {
                    let weak = Rc::downgrade(self);
                    saved.sent(clipboard, content, move || {
                        weak.upgrade().is_some_and(|picker| {
                            !picker.closed.get()
                                && picker.delivery.enabled.get()
                                && picker.delivery.give_back.get()
                                && picker.clipboard_changes.get() == published
                        })
                    });
                }
                DeliveryEffect::PasteSent {}
            }
            desktop_focus::Paste::Partial => DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::PartialInput,
            },
            desktop_focus::Paste::Refused(reason) => {
                glib::timeout_future(Duration::ZERO).await;
                if self.clipboard_changes.get() == published && clipboard.content() == Some(content) {
                    DeliveryEffect::Copied { reason: Some(reason) }
                } else {
                    DeliveryEffect::WriteFailed {}
                }
            }
        };
        if grant.reopen && self.opening.get() == opening && !self.closed.get() {
            self.reopen_pinned();
        }
        effect
    }
}

fn delivered(effect: DeliveryEffect) -> PickerOutcome {
    PickerOutcome::Delivered { effect, word: None }
}

fn chosen(result: Result<gio::File, glib::Error>) -> PickerOutcome {
    match result {
        Ok(file) => match crate::local_path(file) {
            Some(path) => PickerOutcome::Chosen { path: Some(path) },
            None => PickerOutcome::Failed {},
        },
        Err(error) if crate::dismissed(&error) => PickerOutcome::Chosen { path: None },
        Err(_) => PickerOutcome::Failed {},
    }
}
