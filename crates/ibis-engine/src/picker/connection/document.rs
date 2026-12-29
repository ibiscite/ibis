//! A foreground URL names a possible manuscript. Only a press reads it.
//! A second press accepts the named sibling for just this document.
use super::*;
use crate::chosen::Chosen;
use ibis_core::contract::{TextKind, settings::WritingPlace};

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct Manuscript {
    path: PathBuf,
    pub(in crate::picker) chosen: bool,
    remembered: bool,
    remember: bool,
    pub format: &'static str,
    checked: Option<(PathBuf, Fingerprint)>,
}

impl Manuscript {
    fn format_for(document: &Path) -> Option<&'static str> {
        match TextKind::of(document)? {
            TextKind::Latex => settings::declaration::key_format(WritingPlace::Latex),
            TextKind::Markdown | TextKind::Quarto => settings::declaration::key_format(WritingPlace::Markdown),
            TextKind::Typst => Some("typst"),
        }
    }

    pub(super) fn offer(request: &PickerOpenRequest, saved: &settings::Settings) -> Option<Self> {
        let presentation = request.presentation.as_ref()?;
        let raw = presentation.foreground_document.as_deref()?;
        let app = crate::picker::open_destination(request)?;
        if !saved.portable.recent_citations()
            || request.summoned != Some(true)
            || request.reload
            || !request.resume
            || request.file.is_some()
            || request.editor.is_some()
            || request.site.is_some()
            || request.writer_token.is_some()
            || request.choose.is_some()
            || presentation.word_pane
            || presentation.document.is_some()
            || ibis_core::destination::is_browser(&app)
            || delivery::is_writer(&app)
            || crate::picker::format_scope::for_destination(saved, Some(&app), None)
                .project
                .is_some()
        {
            return None;
        }
        let path = raw.strip_prefix("file:///")?;
        if path.len() > 16 * 1024 || path.contains(['?', '#', ' ']) || path.contains(char::is_control) {
            return None;
        }
        for segment in path.split('/') {
            if segment.split('%').skip(1).any(|escape| {
                !escape
                    .as_bytes()
                    .get(..2)
                    .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            }) {
                return None;
            }
            let name = percent_encoding::percent_decode_str(segment).decode_utf8().ok()?;
            if matches!(&*name, "" | "." | "..") || name.contains(['/', '\\']) || name.contains(char::is_control) {
                return None;
            }
        }
        let path = url::Url::parse(raw).ok()?.to_file_path().ok()?;
        TextKind::of(&path)?;

        let shown = request.history_document.as_ref()?;
        if !crate::recents::valid_document(shown) || path.file_name()?.to_str()? != shown.name {
            return None;
        }
        Some(Self {
            chosen: false,
            remembered: false,
            remember: true,
            format: Self::format_for(&path)?,
            path,
            checked: None,
        })
    }

    pub(super) fn chosen(path: &Path, saved: &settings::Settings) -> Option<Self> {
        if !path.is_absolute()
            || path
                .to_str()?
                .chars()
                .any(|c| c.is_control() || ibis_core::model::is_hidden(c))
        {
            return None;
        }
        let path = crate::chosen::file(path).ok()?.to_path_buf();
        let offer = Self {
            chosen: true,
            remembered: false,
            remember: saved.portable.recent_citations(),
            format: Self::format_for(&path)?,
            path,
            checked: None,
        };
        Some(offer.inspect()?.review(saved))
    }

    fn identity(&self) -> Option<(Fingerprint, Fingerprint)> {
        let digest = |p: &Path| Fingerprint::of_bytes(p.as_os_str().as_encoded_bytes());
        Some((digest(&self.path), digest(self.file()?)))
    }

    pub(super) fn review(mut self, saved: &settings::Settings) -> Self {
        self.remembered = self.remember
            && self
                .identity()
                .is_some_and(|id| saved.device.document_libraries.contains(&id));
        self
    }

    pub(super) fn permitted(&self, saved: &settings::Settings) -> bool {
        (!self.remember || saved.portable.recent_citations())
            && (!self.remembered
                || self
                    .identity()
                    .is_some_and(|id| saved.device.document_libraries.contains(&id)))
    }

    pub(super) fn parked(&self, language: Language) -> String {
        let document = self.path.file_name().unwrap_or_default().to_string_lossy();
        let library = self.file().map(crate::project_name).unwrap_or_default();
        crate::catalogue::say(
            language,
            "picker-manuscript-draft",
            &[("document", &document), ("library", &library)],
        )
    }

    pub(in crate::picker) fn title(&self, language: Language) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        if self.remember
            && let Some(file) = self.file()
        {
            let id = if self.remembered {
                "picker-manuscript-again"
            } else {
                "picker-manuscript-offer"
            };
            return crate::catalogue::say(
                language,
                id,
                &[("library", &crate::project_name(file)), ("document", &name)],
            );
        }
        crate::catalogue::say(language, "picker-manuscript-own", &[("document", &name)])
    }
    pub(in crate::picker) fn file(&self) -> Option<&Path> {
        self.checked.as_ref().map(|(path, _)| path.as_path())
    }

    pub(super) fn inspect(&self) -> Option<Self> {
        let cancel = Cancellation::default().within(Duration::from_secs(2));
        let (file, read) = crate::service::document::sibling_bibliography(&Chosen::saved(&self.path), &cancel)?;
        if let Some(previous) = &self.checked
            && (previous.0 != file || previous.1 != read)
        {
            return None;
        }
        ibis_sources::zotero_local::closed::with_local_file(
            &file,
            Arc::new(move || cancel.is_cancelled()),
            Duration::from_secs(1),
            |_| (),
        )
        .ok()??;
        Some(Self {
            checked: Some((file, read)),
            ..self.clone()
        })
    }
}

impl Connection<'_> {
    /// A reload from another document in the same app never inherits this choice.
    pub(super) fn accepted_manuscript(
        &self,
        request: &PickerOpenRequest,
        saved: &settings::Settings,
    ) -> Option<Manuscript> {
        if !request.reload
            || !request.resume
            || request.summoned != Some(false)
            || request.file.is_some()
            || request.editor.is_some()
            || request.choose.is_some()
            || request.writer_token.is_some()
            || request
                .presentation
                .as_ref()
                .is_some_and(|p| p.word_pane || p.document.is_some())
            || request.history_document != self.history_document
            || request.identity != self.target_identity
            || request.site.is_some()
            || crate::picker::open_destination(request) != self.target
            || crate::picker::format_scope::for_destination(saved, self.target.as_ref(), None)
                .project
                .is_some()
        {
            return None;
        }
        let runner = self.runner.as_ref()?;
        let accepted = runner.switch_to.as_ref().or(runner.manuscript.as_ref())?;
        if !accepted.permitted(saved) || request.history_document.is_none() && !accepted.chosen {
            return None;
        }
        let checked = accepted.inspect()?;
        if runner.switch_to.is_some() && checked.remember && !checked.remembered {
            let identity = checked.identity()?;
            self.owner()
                .change(|saved| {
                    if !checked.permitted(saved) {
                        return Err(settings::SettingsError::Changed);
                    }
                    let recent = &mut saved.device.document_libraries;
                    recent.retain(|(document, _)| document != &identity.0);
                    recent.insert(0, identity);
                    recent.truncate(32);
                    Ok(())
                })
                .ok()?;
        }
        Some(checked)
    }
}
