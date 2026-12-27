//! A manuscript the person already let Ibis read can suggest a library.
//! A window title, history identity or editor request grants no such access.
use super::*;
use crate::chosen::Chosen;
use crate::settings::LibrarySetting;
use ibis_core::contract::TextKind;
use ibis_core::contract::settings::WritingPlace;
use ibis_core::destination::FormatFrom;

/// Keep the path and the exact document behind the row in the engine.
#[derive(PartialEq, Eq)]
pub struct DocumentLibrary {
    revision: u64,
    document: Chosen,
    fingerprint: Fingerprint,
    file: PathBuf,
    format: &'static str,
}

impl DocumentLibrary {
    pub fn name(&self) -> String {
        crate::project_name(&self.file)
    }

    pub fn format(&self) -> &'static str {
        self.format
    }
}

impl Connection<'_> {
    /// Inspect the granted manuscript and sibling metadata only. The opening
    /// may have no library yet, but an explicit choice always takes precedence.
    pub fn suggest_document_library(&self, document: &Chosen, cancel: &Cancellation) -> Option<DocumentLibrary> {
        let revision = self.session.document_offer_revision()?;
        let scope = self.session.scope()?;
        if scope.project.is_some()
            || matches!(scope.from, FormatFrom::App | FormatFrom::Editor | FormatFrom::Writing)
            || self.selection.as_ref().is_some_and(|selection| selection.explicit)
            || self.citing.as_ref() != self.source()
            || self.practice.is_some()
            || cancel.is_cancelled()
        {
            return None;
        }
        let loaded = settings::load_at_once(&self.settings);
        let saved = loaded.cites().ok()?;
        if saved.chosen() != self.source()
            || !crate::picker::scope_is_current(scope, Some(saved), self.target.as_ref(), self.site.as_ref())
        {
            return None;
        }
        let format = match TextKind::of(document)? {
            TextKind::Latex => settings::declaration::key_format(WritingPlace::Latex)?,
            TextKind::Markdown | TextKind::Quarto => settings::declaration::key_format(WritingPlace::Markdown)?,
            TextKind::Typst => "typst",
        };
        let (file, fingerprint) = crate::service::document::sibling_bibliography(document, cancel)?;
        if matches!(self.source(), Some(LibrarySetting::Bibtex(current)) if current == &file)
            && scope.format.as_deref() == Some(format)
        {
            return None;
        }
        Some(DocumentLibrary {
            revision,
            document: document.clone(),
            fingerprint,
            file,
            format,
        })
    }

    /// On an explicit press, recheck the foreground document, contents,
    /// library and preferences. This returns a choice for the ordinary
    /// library-opening path without changing the open library or settings.
    pub fn confirm_document_library(
        &self,
        offered: DocumentLibrary,
        current: &Chosen,
        cancel: &Cancellation,
    ) -> Option<(LibrarySetting, &'static str)> {
        if current != &offered.document
            || self.session.document_offer_revision()? != offered.revision
            || self.suggest_document_library(current, cancel)? != offered
        {
            return None;
        }
        Some((LibrarySetting::Bibtex(offered.file), offered.format))
    }
}
