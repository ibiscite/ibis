//! Project only commands the selected document or library can perform.
use crate::home::{Target, Words};
use ibis_core::contract::home::{HomeAction, HomeBatch, HomeOffer};
use std::path::Path;

impl Words {
    pub(crate) fn action(self, offer: HomeOffer, target: &Target) -> HomeAction {
        use Target::*;
        if let Ability { request, .. } = target {
            let id = format!("{}-title", request.id);
            return HomeAction {
                target: target.shape(offer),
                line: None,
                batch: None,
                label: self.get(&id),
                label_id: id,
                help: self.get(&format!("{}-help", request.id)),
            };
        }
        let (id, help) = match target {
            // Its words are in its folder.
            Ability { .. } => unreachable!(),
            CheckDocument { .. } => ("home-check-document", "home-check-document-help"),
            CompareReply { .. } => ("reply-compare", "reply-compare-help"),
            RevealReply { .. } => ("reply-reveal", "home-reveal-file-help"),
            CopyReply { .. } => ("reply-copy", "reply-copy-help"),
            OpenDocument { .. } => ("home-open-document", "setup-open-file-help"),
            Reveal { .. } => ("home-reveal-file", "home-reveal-file-help"),
            OpenLink { .. } => ("app-open-link-title", "home-open-link-help"),
            ZoteroCollection { confirm: None, .. } => ("collection-preview", "collection-preview-help"),
            ZoteroCollection { .. } => ("collection-create", "collection-create-help"),
            CompareSet { .. } => ("home-compare-set", "home-compare-set-help"),
            PageReview { .. } => ("home-pages-review", "home-pages-review-help"),
            PageCorrections { .. } => ("home-pages-save", "home-pages-limits"),
            FreeQuote { .. } => ("home-check-free-copy", "home-check-free-copy-help"),
            BackToCheck { .. } => ("home-back-to-check", "home-back-to-check-help"),
            Archive { .. } => ("home-archive-snapshot", "picker-online-archive"),
            NewWorks { shown: false, .. } => ("home-new-works", "home-new-works-help"),
            NewWorks { .. } => ("home-new-works-search", "home-new-works-search-help"),
            Carry { from: None, .. } => ("home-carry", "home-carry-help"),
            Carry { confirm: None, .. } => ("home-carry-show", "home-carry-show-help"),
            Carry { .. } => ("home-carry-do", "home-carry-do-help"),
            Add { entries, .. } if entries.len() == 1 => ("home-fix-add", "home-review-help"),
            Add { .. } => ("home-review-changes", "home-fix-add"),
            Rename(_) => ("home-fix-rename", "home-fix-rename-help"),
            ChooseMark(_) => ("home-mark-choose", "home-mark-choose-help"),
            FillMark(..) => ("home-mark-fill", "home-mark-fill-help"),
            SaveRevision { .. } => ("revision-save", "revision-save-help"),
            CheckLibrary => ("home-check-library", "home-check-library-help"),
            Merge => ("home-merge", "home-merge-help"),
            GiveKeys { .. } => ("home-give-keys", "home-review-help"),
            TidyFile { .. } => ("home-tidy-file", "home-review-help"),
            RenameFiles { .. } => ("home-rename-files", "home-review-help"),
            FreePdfs { .. } => ("home-free-pdfs", "home-review-help"),
            Correct { .. } => ("home-review-changes", "home-review-help"),
        };
        let filename = |file: &Path| file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = |key| match target {
            ZoteroCollection { name, .. } => self.with(key, &[("library", name)]),
            CompareSet { set, .. } => self.with(key, &[("file", &filename(set))]),
            Add { file, .. } if key == "home-fix-add" => self.with(key, &[("file", &filename(file))]),
            Rename(rename) => self.with(key, &[("from", &rename.from), ("to", &rename.to), ("key", &rename.to)]),
            _ => self.get(key),
        };
        HomeAction {
            target: target.shape(offer),
            line: match target {
                Rename(rename) => Some(rename.shown.clone()),
                FillMark(_, shown) => Some(shown.clone()),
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
