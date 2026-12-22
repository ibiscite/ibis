//! Project only commands the selected document or library can perform.
use crate::home::Words;
use ibis_core::contract::actions::Confirmation::{Direct, Review};
use ibis_core::contract::home::{HomeAction, HomeTarget};
use std::path::Path;

impl Words {
    pub(crate) fn action(self, revision: u64, target: HomeTarget) -> HomeAction {
        use HomeTarget::*;
        let (id, help, consent) = match &target {
            CopyCitation { .. } => ("home-recopy", "home-recopy", Direct),
            OpenReference { .. } => ("home-open-reference", "home-open-reference", Direct),
            CheckDocument { .. } => ("home-check-document", "home-check-document-help", Direct),
            OpenDocument { .. } => ("home-open-document", "setup-open-file-help", Direct),
            Reveal { .. } => ("home-reveal-file", "home-reveal-file-help", Direct),
            OpenLink { .. } => ("app-open-link-title", "home-open-link-help", Direct),
            ZoteroCollection { confirm: None, .. } => ("collection-preview", "collection-preview-help", Direct),
            ZoteroCollection { .. } => ("collection-create", "collection-create-help", Review),
            Archive { .. } => ("home-archive-snapshot", "picker-online-archive", Direct),
            Add { entries, .. } if entries.len() == 1 => ("home-fix-add", "home-review-help", Review),
            Add { .. } => ("home-review-changes", "home-fix-add", Review),
            Rename { .. } => ("home-fix-rename", "home-fix-rename-help", Review),
            CheckLibrary {} => ("home-check-library", "home-check-library-help", Direct),
            TidyFile { .. } => ("home-tidy-file", "home-review-help", Review),
            RenameFiles { .. } => ("home-rename-files", "home-review-help", Review),
            FreePdfs { .. } => ("home-free-pdfs", "home-review-help", Review),
        };
        let text = |key| match &target {
            ZoteroCollection { name, .. } => self.with(key, &[("library", name)]),
            Add { file, .. } if key == "home-fix-add" => {
                let name = Path::new(file).file_name().unwrap_or_default().to_string_lossy();
                self.with(key, &[("file", &name)])
            }
            Rename { from, to, .. } if key == "home-fix-rename-help" => self.with(key, &[("from", from), ("to", to)]),
            Rename { to, .. } => self.with(key, &[("key", to)]),
            _ => self.get(key),
        };
        let label = text(id);
        let description = text(help);
        HomeAction {
            target,
            revision,
            consent,
            label_id: id.into(),
            short_label_id: id.into(),
            accessible_name_id: id.into(),
            help_id: help.into(),
            short_label: label.clone(),
            accessible_name: label.clone(),
            label,
            help: description,
        }
    }
}

pub(crate) fn web_link(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|link| matches!(link.scheme(), "https" | "http") && link.has_host())
}
