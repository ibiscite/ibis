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
            let count = news
                .clipboard_guard
                .filter(|guard| *guard == self.press_guard())
                .map(|_| self.clipboard_changes.get());
            self.perform(&news.task, count).await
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
            PickerTask::Away {} => {
                let shown = window.is_visible();
                if shown {
                    // Opened from Writer's menu, it may not know the window before it.
                    self.delivery.focus.handoff();
                    self.step_aside(&window);
                }
                shown
            }
            PickerTask::Back {} => {
                self.reopen_pinned();
                true
            }
            PickerTask::UseOwnLibrary {} | PickerTask::PracticeComplete { .. } => {
                let Some(view) = self
                    .welcome
                    .get()
                    .filter(|v| window.is_modal() && v.waiting_for_shortcut())
                else {
                    return PickerOutcome::Failed {};
                };
                if let PickerTask::PracticeComplete { citation, items } = task {
                    view.practice_landed(citation.clone(), items.clone());
                } else {
                    view.use_own_library();
                }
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
            PickerTask::Chosen { works } | PickerTask::Share { works } => {
                let Some(share) = self.share.get().filter(|_| !works.is_empty()) else {
                    return PickerOutcome::Failed {};
                };
                self.step_aside(&window);
                share(works.iter().map(|work| work.item.clone()).collect());
                true
            }
            PickerTask::Home { page } => {
                let action = match page.as_str() {
                    "library" => "app.ibis-window",
                    "add-reference" => "app.add-reference",
                    "cited-since-opening" => "app.cited-since-opening",
                    "check-library" => "app.check-library",
                    "added-by-ai" => "app.review-ai-additions",
                    _ => return PickerOutcome::Failed {},
                };
                if page != "check-library" {
                    self.step_aside(&window);
                }
                self.search.activate_action(action, None).is_ok()
            }
            PickerTask::Help {} => {
                self.show_key_help(&window);
                true
            }
            PickerTask::LocateLibrary {} => {
                self.open_chooser(true);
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
            PickerTask::QuickLook { title, item, files } => self.quick_look(title, item, files),
            PickerTask::Read {
                item,
                attachment,
                printed,
                words,
            } => {
                self.open_preview(
                    item,
                    attachment.clone(),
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
            PickerTask::Drag { provider, content } => self.start_drag(provider, content),
            PickerTask::Capture {
                source: PickerCapture::Screenshot,
            } => return self.copied_screenshot(&window, count).await,
            PickerTask::Capture {
                source: PickerCapture::Photo,
            } => {
                return self.read_page_photo(&window).await;
            }
            PickerTask::Capture {
                source: PickerCapture::Screen,
            } => {
                use crate::screen_text::{self, Failure};
                let Some(app) = window.application() else {
                    return PickerOutcome::Failed {};
                };
                let opening = self.opening.get();
                let _outside = Outside::new(self);
                let result = screen_text::read(&window, &app, catalogue::language().tag()).await;
                if self.closed.get() || opening != self.opening.get() {
                    return PickerOutcome::Done {};
                }
                window.present();
                return match result {
                    Ok(lines) => PickerOutcome::Text { text: lines.join("\n") },
                    Err(Failure::Cancelled) => PickerOutcome::Done {},
                    Err(Failure::NoCapture) => PickerOutcome::Failed {},
                    Err(Failure::NoReader) => PickerOutcome::NoReader {},
                };
            }
            PickerTask::Capture {
                source: PickerCapture::Clipboard | PickerCapture::ClipboardMatch,
            } => {
                if count == Some(self.clipboard_changes.get())
                    && let Ok(Some(text)) = self.search.clipboard().read_text_future().await
                    && count == Some(self.clipboard_changes.get())
                {
                    return PickerOutcome::Text { text: text.to_string() };
                }
                false
            }
            PickerTask::CheckDocument {} => {
                let _outside = Outside::new(self);
                match chosen(gtk::FileDialog::new().open_future(Some(&window)).await) {
                    PickerOutcome::Chosen { path: Some(path) } => self
                        .search
                        .activate_action("app.open-document", Some(&path.to_variant()))
                        .is_ok(),
                    PickerOutcome::Chosen { path: None } => true,
                    _ => false,
                }
            }
            PickerTask::EnableLogin {} => {
                window.is_visible()
                    && settings::login::can_enable()
                    && matches!(
                        settings::login::request(window.surface(), true, &word("general-login-description")).await,
                        Ok(true)
                    )
            }
            PickerTask::RestartUpdate { version } => {
                let opening = self.opening.get();
                if settings::updates::still_ready(version).await
                    && opening == self.opening.get()
                    && !self.closed.get()
                    && window.is_active()
                    && self.search.text().is_empty()
                    && !self.composing.get()
                    && self
                        .scene
                        .borrow()
                        .as_ref()
                        .is_some_and(|scene| scene.citation.is_none())
                    && let Some(app) = window.application()
                {
                    settings::updates::relaunch(&app);
                    true
                } else {
                    false
                }
            }
            PickerTask::CopyCrashReport { written } => {
                let opening = self.opening.get();
                let active = || self.opening.get() == opening && window.is_active() && window.is_visible();
                if active()
                    && count == Some(self.clipboard_changes.get())
                    && let Some(text) = self.report.as_ref().and_then(|r| r.read(*written))
                    && let Some(count) = count
                {
                    self.copy_if(&text, None, None, count, active).await
                } else {
                    false
                }
            }
            PickerTask::CopyFile { uri } => {
                let file = gio::File::for_uri(uri);
                let regular = file.is_native()
                    && file.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
                        == gio::FileType::Regular;
                let Some(count) = count.filter(|_| regular) else {
                    return PickerOutcome::Failed {};
                };
                let _write = self.delivery.clipboard.write.lock().await;
                let files = gdk::FileList::from_array(&[file]);
                self.publish_copy(&gdk::ContentProvider::for_value(&files.to_value()), count)
            }
            PickerTask::Word { .. }
            | PickerTask::Restart {}
            | PickerTask::ShareFile { .. }
            | PickerTask::Permission { .. }
            | PickerTask::Capture { .. } => false,
        };
        if ok {
            PickerOutcome::Done {}
        } else {
            PickerOutcome::Failed {}
        }
    }

    pub(super) fn publish_copy(&self, content: &gdk::ContentProvider, count: u64) -> bool {
        let clipboard = self.search.clipboard();
        self.clipboard_changes.get() == count
            && !self.closed.get()
            && clipboard.set_content(Some(content)).is_ok()
            && clipboard.content().as_ref() == Some(content)
    }

    pub(super) async fn copy(&self, text: &str, html: Option<&str>, rtf: Option<&str>, count: u64) -> bool {
        self.copy_if(text, html, rtf, count, || true).await
    }

    async fn copy_if(
        &self,
        text: &str,
        html: Option<&str>,
        rtf: Option<&str>,
        count: u64,
        active: impl FnOnce() -> bool,
    ) -> bool {
        if text.contains('\0') {
            return false;
        }
        let _write = self.delivery.clipboard.write.lock().await;
        let content = citation_content(text, html, rtf);
        if !active() || !self.publish_copy(&content, count) {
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
                if !grant.reopen && current() {
                    self.step_aside(window);
                }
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
        let turn = self.escapes.get();
        let pending = || self.escapes.get() == turn;
        let deadline = Instant::now() + Duration::from_millis(PASTE_DEADLINE_MS);
        let _write = self.delivery.clipboard.write.lock().await;
        let can_paste = || can_copy() && pending() && self.delivery.focus.captured();
        if !can_paste() {
            return DeliveryEffect::Stopped {};
        }
        let display = self.search.display();
        let clipboard = display.clipboard();
        let saved = if grant.give_back && self.delivery.enabled.get() {
            crate::give_back::Saved::capture(&clipboard, &self.delivery, &grant.text, deadline, can_paste).await
        } else {
            None
        };
        if !can_paste() {
            return DeliveryEffect::Stopped {};
        }
        let content = citation_content(&grant.text, grant.html.as_deref(), grant.rtf.as_deref());
        let content = if self.delivery.focus.x11_target().is_none() {
            crate::taken::Watched::new(content).upcast()
        } else {
            content
        };
        let publish = |provider: &gdk::ContentProvider| self.publish_copy(provider, before);
        let Some(content) = (match &saved {
            Some(saved) => saved.publish(&clipboard, content, publish),
            None => publish(&content).then_some(content),
        }) else {
            return DeliveryEffect::WriteFailed {};
        };
        let published = self.clipboard_changes.get();
        let keyboard = self.delivery.keyboard.borrow().clone();
        if !self.delivery.focus.captured() {
            return DeliveryEffect::Stopped {};
        }
        let target = self.delivery.focus.x11_target();
        self.delivery.focus.handoff();
        self.step_aside(window);
        let pasted = if self.delivery.enabled.get() {
            self.delivery
                .focus
                .paste(&display, &content, keyboard.as_deref(), deadline, grant.reopen, || {
                    pending()
                        && !window.is_visible()
                        && !self.closed.get()
                        && self.delivery.enabled.get()
                        && self.opening.get() == opening
                        && self.clipboard_changes.get() == published
                })
                .await
        } else {
            desktop_focus::Paste::Refused(CopyReason::PasteUnavailable)
        };
        // Once dispatch started, Escape cannot change the receipt or restoration.
        let effect = match pasted {
            desktop_focus::Paste::Sent | desktop_focus::Paste::Partial => {
                let current =
                    || self.clipboard_changes.get() == published && clipboard.content().as_ref() == Some(&content);
                let (taken, received) = match content.downcast_ref::<crate::taken::Watched>() {
                    Some(watched) => (watched.taken(current).await, None),
                    None => {
                        let received = crate::give_back::received(&clipboard, target, current).await;
                        (received.is_some(), received)
                    }
                };
                if pasted == desktop_focus::Paste::Partial {
                    DeliveryEffect::Unknown {
                        uncertainty: PasteUncertainty::PartialInput,
                    }
                } else if taken {
                    if let (Some(saved), Some(received)) = (saved, received) {
                        let weak = Rc::downgrade(self);
                        saved.sent(received, clipboard, content, move || {
                            weak.upgrade().is_some_and(|picker| {
                                !picker.closed.get()
                                    && picker.delivery.enabled.get()
                                    && picker.delivery.give_back.get()
                                    && picker.clipboard_changes.get() == published
                            })
                        });
                    }
                    DeliveryEffect::PasteSent {}
                } else {
                    DeliveryEffect::Unknown {
                        uncertainty: PasteUncertainty::NoAnswer,
                    }
                }
            }
            desktop_focus::Paste::Refused(CopyReason::TargetChanged | CopyReason::NoTarget) => {
                DeliveryEffect::Stopped {}
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, CreateWindowAux, InputFocus, WindowClass},
        rust_connection::RustConnection,
    };

    // A separate X client takes the requested text after receiving Ctrl+V.
    struct Editor {
        x: RustConnection,
        window: u32,
        selection: u32,
        utf8: u32,
    }

    impl Editor {
        fn new() -> Self {
            let (x, screen) = x11rb::connect(None).unwrap();
            let window = x.generate_id().unwrap();
            x.create_window(
                0,
                window,
                x.setup().roots[screen].root,
                0,
                0,
                2,
                2,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new().override_redirect(1),
            )
            .unwrap()
            .check()
            .unwrap();
            x.map_window(window).unwrap().check().unwrap();
            let selection = x.intern_atom(false, b"CLIPBOARD").unwrap().reply().unwrap().atom;
            let utf8 = x.intern_atom(false, b"UTF8_STRING").unwrap().reply().unwrap().atom;
            Self {
                x,
                window,
                selection,
                utf8,
            }
        }

        async fn read(&self) -> String {
            glib::timeout_future(Duration::from_millis(100)).await;
            self.x
                .convert_selection(self.window, self.selection, self.utf8, self.utf8, 0u32)
                .unwrap()
                .check()
                .unwrap();
            for _ in 0..100 {
                glib::timeout_future(Duration::from_millis(5)).await;
                let data = self
                    .x
                    .get_property(true, self.window, self.utf8, self.utf8, 0, 256)
                    .unwrap()
                    .reply()
                    .unwrap();
                if !data.value.is_empty() {
                    return String::from_utf8(data.value).unwrap();
                }
            }
            panic!("the editor received no text");
        }

        async fn handoff(&self, view: &PickerWindow, text: &str) -> DeliveryEffect {
            let picker = &view.picker;
            view.window.present();
            glib::timeout_future(Duration::from_millis(80)).await;
            self.x
                .set_input_focus(InputFocus::PARENT, self.window, 0u32)
                .unwrap()
                .check()
                .unwrap();
            picker.delivery.focus.capture(&gtk::Window::new(), false);
            assert_eq!(picker.delivery.focus.x11_target(), Some(self.window));
            let grant = PickerHandOver {
                action: DeliveryAction::Paste,
                give_back: picker.delivery.give_back.get(),
                text: text.into(),
                html: None,
                rtf: None,
                before: None,
                word: None,
                over: None,
                reopen: false,
            };
            picker
                .deliver(view.window.upcast_ref(), &grant, picker.clipboard_changes.get())
                .await
        }

        async fn paste(&self, view: &PickerWindow, text: &str) -> DeliveryEffect {
            let (effect, fetched) = futures_util::join!(self.handoff(view, text), self.read());
            assert_eq!(fetched, text);
            effect
        }
    }

    fn opened(id: &str) -> PickerWindow {
        let view = super::super::tests::new_window(id);
        view.picker.delivery.enabled.set(true);
        view
    }

    #[gtk::test]
    #[ignore = "requires a disposable X11 display"]
    fn copy_cannot_replace_a_paste_the_editor_has_not_fetched() {
        let view = opened("org.ibiscite.Test.SlowPaste");
        let editor = Editor::new();
        let picker = &view.picker;
        glib::MainContext::default().block_on(async {
            let copy = async {
                while view.window.is_visible() {
                    glib::timeout_future(Duration::from_millis(5)).await;
                }
                picker.copy("Abara", None, None, picker.clipboard_changes.get()).await
            };
            let (effect, _) = futures_util::join!(editor.paste(&view, "Corvo"), copy);
            assert_eq!(effect, DeliveryEffect::PasteSent {});
        });
        view.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable X11 display"]
    fn losing_the_selection_before_the_editor_reads_it_is_uncertain() {
        let view = opened("org.ibiscite.Test.InterveningCopy");
        let editor = Editor::new();
        glib::MainContext::default().block_on(async {
            let copy = async {
                while view.window.is_visible() {
                    glib::timeout_future(Duration::from_millis(5)).await;
                }
                editor
                    .x
                    .set_selection_owner(editor.window, editor.selection, 0u32)
                    .unwrap()
                    .check()
                    .unwrap();
            };
            let (effect, _) = futures_util::join!(editor.handoff(&view, "Corvo"), copy);
            assert_eq!(
                effect,
                DeliveryEffect::Unknown {
                    uncertainty: PasteUncertainty::NoAnswer
                }
            );
        });
        view.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable X11 display"]
    fn quick_pastes_restore_the_original_and_yield_to_an_intervening_copy() {
        let view = opened("org.ibiscite.Test.QuickPastes");
        let editor = Editor::new();
        let picker = &view.picker;
        let clipboard = picker.search.clipboard();
        picker.delivery.give_back.set(true);
        let original = gdk::ContentProvider::for_value(&"Tide".to_value());
        clipboard.set_content(Some(&original)).unwrap();
        picker.delivery.clipboard.restored.set(Some(&original));
        glib::MainContext::default().block_on(async {
            for name in ["Corvo", "Abara"] {
                assert_eq!(editor.paste(&view, name).await, DeliveryEffect::PasteSent {});
            }
            glib::timeout_future(Duration::from_millis(1100)).await;
            assert_eq!(clipboard.read_text_future().await.unwrap().as_deref(), Some("Tide"));
            assert_eq!(editor.paste(&view, "Bellandi").await, DeliveryEffect::PasteSent {});
            editor
                .x
                .set_selection_owner(editor.window, editor.selection, 0u32)
                .unwrap()
                .check()
                .unwrap();
            glib::timeout_future(Duration::from_millis(1100)).await;
            assert_eq!(
                editor
                    .x
                    .get_selection_owner(editor.selection)
                    .unwrap()
                    .reply()
                    .unwrap()
                    .owner,
                editor.window
            );
        });
        view.window.destroy();
    }
}
