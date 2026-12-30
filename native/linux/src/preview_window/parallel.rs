//! The two Readers can have separate engine connections. Ask each about its own selection.
use super::*;
use ibis_core::contract::{Fingerprint, preview::PreviewParallelPassage};

thread_local! {
    static ORIGINAL: RefCell<Option<(std::rc::Weak<Reader>, u64)>> = const { RefCell::new(None) };
}

impl Reader {
    fn has_passage(&self, id: u64) -> bool {
        self.ready()
            .is_some_and(|screen| screen.selection.as_ref().is_some_and(|s| s.id == id))
    }

    async fn checked_passage(
        self: &Rc<Self>,
        id: u64,
        original: Option<Fingerprint>,
    ) -> Result<PreviewParallelPassage, String> {
        let drawn = self.drawn().ok_or_else(|| word("preview-original-needed"))?;
        let action = if original.is_some() {
            Action::CompareTranslation
        } else {
            Action::UseOriginal
        };
        let mut request = self.request(action).ok_or_else(|| word("preview-original-needed"))?;
        request.original = original;
        let current = || self.has_passage(id) && self.current(drawn);
        let result = self.client.request_preview_act(&request, current).await;
        if current() {
            self.show();
        }
        match result {
            Ok(Reply::Parallel { value }) if current() => Ok(value),
            Ok(Reply::Failure { message, .. }) => Err(message),
            _ if !current() => Err(word("preview-original-needed")),
            Err(error) => Err(error.to_string()),
            _ => Err(word("picker-native-request-failed")),
        }
    }

    pub(super) async fn two_languages(self: &Rc<Self>, action: Action, selection: Option<u64>) -> Result<(), String> {
        let id = selection.ok_or_else(|| word("pdf-selection-required"))?;
        if action == Action::UseOriginal {
            self.checked_passage(id, None).await?;
            ORIGINAL.with(|slot| slot.replace(Some((Rc::downgrade(self), id))));
            self.say(&word("preview-original-ready"));
            return Ok(());
        }
        let (reader, first) = ORIGINAL
            .with(|slot| {
                let pin = slot.borrow();
                let (reader, first) = pin.as_ref()?;
                Some((reader.upgrade()?, *first))
            })
            .ok_or_else(|| word("preview-original-needed"))?;
        let (Some(left), Some(right)) = (reader.drawn(), self.drawn()) else {
            return Ok(());
        };
        let current = || reader.current(left) && self.current(right);
        let original = reader.checked_passage(first, None).await?;
        if !current() {
            return Ok(());
        }
        let translation = self.checked_passage(id, Some(original.revision.clone())).await?;
        if !current() || !reader.has_passage(first) {
            return Err(word("preview-original-needed"));
        }
        let Some(window) = self.window.upgrade() else {
            return Ok(());
        };
        let dialog = adw::AlertDialog::new(Some(&word("preview-two-languages")), None);
        let parts = column();
        for part in [original, translation] {
            let source = gtk::Label::builder().label(&part.source).wrap(true).xalign(0.0).build();
            source.add_css_class("heading");
            parts.append(&source);
            let text = gtk::Label::builder()
                .label(&part.text)
                .selectable(true)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .yalign(0.0)
                .build();
            let scroll = scroller(&text);
            scroll.set_min_content_height(120);
            parts.append(&scroll);
        }
        dialog.set_extra_child(Some(&parts));
        dialog.add_response("original", &word("preview-show-original"));
        dialog.add_response("translation", &word("preview-show-translation"));
        dialog.add_response("close", &word("onboarding-card-close"));
        dialog.set_close_response("close");
        let (target, selected) = match dialog.choose_future(Some(&window)).await.as_str() {
            "original" => (&reader, first),
            "translation" => (self, id),
            _ => return Ok(()),
        };
        if !current() {
            return Ok(());
        }
        let checked = target.checked_passage(selected, None).await?;
        if current()
            && let Some(window) = target.window.upgrade()
        {
            target.navigate(checked.place);
            window.present();
        }
        Ok(())
    }
}
