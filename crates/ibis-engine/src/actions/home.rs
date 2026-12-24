//! Project only commands the selected document or library can perform.
use crate::home::{Target, Words};
use ibis_core::contract::home::{HomeAction, HomeBatch, HomeOffer};
use std::path::Path;

impl Words {
    pub(crate) fn action(self, offer: HomeOffer, target: &Target) -> HomeAction {
        use Target::*;
        let (id, help) = match target {
            CheckDocument { .. } => ("home-check-document", "home-check-document-help"),
            OpenDocument { .. } => ("home-open-document", "setup-open-file-help"),
            OpenFile { .. } => ("home-open-file", "setup-open-file-help"),
            Reveal { .. } => ("home-reveal-file", "home-reveal-file-help"),
            OpenLink { .. } => ("app-open-link-title", "home-open-link-help"),
            ZoteroCollection { confirm: None, .. } => ("collection-preview", "collection-preview-help"),
            ZoteroCollection { .. } => ("collection-create", "collection-create-help"),
            Archive { .. } => ("home-archive-snapshot", "picker-online-archive"),
            Add { entries, .. } if entries.len() == 1 => ("home-fix-add", "home-review-help"),
            Add { .. } => ("home-review-changes", "home-fix-add"),
            Rename(_) => ("home-fix-rename", "home-fix-rename-help"),
            SearchLibrary { .. } => ("home-show-references", "home-show-references-help"),
            Leave { .. } => ("home-attention-leave", "home-attention-leave-help"),
            ShowAgain { .. } => ("home-attention-show", "home-attention-show-help"),
            ReviewAdditions => ("home-review-additions", "home-review-additions-help"),
            CheckLibrary => ("home-check-library", "home-check-library-help"),
            TidyFile { .. } => ("home-tidy-file", "home-review-help"),
            RenameFiles { .. } => ("home-rename-files", "home-review-help"),
            FreePdfs { .. } => ("home-free-pdfs", "home-review-help"),
            Correct { .. } => ("home-review-changes", "home-review-help"),
        };
        let filename = |file: &Path| file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = |key| match target {
            ZoteroCollection { name, .. } => self.with(key, &[("library", name)]),
            Add { file, .. } if key == "home-fix-add" => self.with(key, &[("file", &filename(file))]),
            Rename(rename) => self.with(key, &[("from", &rename.from), ("to", &rename.to), ("key", &rename.to)]),
            _ => self.get(key),
        };
        HomeAction {
            target: target.shape(offer),
            line: match target {
                Rename(rename) => Some(rename.shown.clone()),
                _ => None,
            },
            batch: match target {
                Add { file, entries, .. } if entries.len() > 1 => Some(HomeBatch {
                    path: file.display().to_string(),
                    name: filename(file),
                    entries: entries
                        .iter()
                        .map(|entry| entry.key.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                }),
                _ => None,
            },
            label_id: id.into(),
            label: text(id),
            help: text(help),
        }
    }
}

pub(crate) fn web_link(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|link| matches!(link.scheme(), "https" | "http") && link.has_host())
}
