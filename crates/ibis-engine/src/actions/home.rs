//! Project only commands the selected document or library can perform.
use crate::home::{Target, Words};
use ibis_core::contract::home::{HomeAction, HomeOffer};

impl Words {
    pub(crate) fn action(self, offer: HomeOffer, target: &Target) -> HomeAction {
        use Target::*;
        if let Ability { request, .. } = target {
            let id = format!("{}-title", request.id);
            let word = |key: &str| match &request.second {
                Some(file) => self.with(
                    key,
                    &[("file", &file.file_name().unwrap_or_default().to_string_lossy())],
                ),
                None => self.get(key),
            };
            return HomeAction {
                target: target.shape(offer),
                line: None,
                batch: None,
                label: word(&id),
                label_id: id,
                help: word(&format!("{}-help", request.id)),
            };
        }
        let (id, help) = match target {
            // Its words are in its folder.
            Ability { .. } => unreachable!(),
            CheckDocument { .. } => ("home-check-document", "home-check-document-help"),
            WithFile { id, .. } => {
                let label_id = format!("{id}-title");
                return HomeAction {
                    target: target.shape(offer),
                    line: None,
                    batch: None,
                    label: self.get(&label_id),
                    label_id,
                    help: self.get(&format!("{id}-help")),
                };
            }
            OpenDocument { .. } => ("home-open-document", "setup-open-file-help"),
            Reveal { .. } => ("home-reveal-file", "home-reveal-file-help"),
            OpenLink { .. } => ("app-open-link-title", "home-open-link-help"),
            Prepared(job) => return job.action(target.shape(offer)),
            BackToCheck { .. } => ("home-back-to-check", "home-back-to-check-help"),
            Carry { from: None, .. } => ("home-carry", "home-carry-help"),
            Carry { confirm: None, .. } => ("home-carry-show", "home-carry-show-help"),
            Carry { .. } => ("home-carry-do", "home-carry-do-help"),
            Bib(review) => return review.action(self, target.shape(offer)),
            SaveRevision { .. } => ("revision-save", "revision-save-help"),
            LibraryReport { id, .. } => {
                return HomeAction {
                    target: target.shape(offer),
                    line: None,
                    batch: None,
                    label_id: format!("home-{id}"),
                    label: self.get(&format!("{id}-title")),
                    help: self.get(&format!("{id}-help")),
                };
            }
            System(action) => return action.as_ref().clone(),
        };
        HomeAction {
            target: target.shape(offer),
            line: None,
            batch: None,
            label_id: id.into(),
            label: self.get(id),
            help: self.get(help),
        }
    }
}

pub(crate) fn web_link(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|link| matches!(link.scheme(), "https" | "http") && link.has_host())
}
