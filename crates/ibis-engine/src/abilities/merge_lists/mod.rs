use super::{Ability, Online, Reads, Run, Takes, window::Library};
use ibis_core::contract::home::{HomeAction, HomeLibraryChange::*, HomeTarget};

pub(super) static ABILITY: Ability = Ability {
    id: "merge-lists",
    mode: Some("bib merge"),
    docs: "Review the other file against the open bibliography and choose which entries and fields to keep.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Library(Library {
        accepts: |change| matches!(change, ReadMerge { .. } | DropFiles { .. }),
        writes: |_| false,
        button: Some(|work| {
            work.merge_library().ok()?;
            let offer = ABILITY.offer(work.words);
            Some(Target::System(Box::new(HomeAction {
                target: HomeTarget::Merge {
                    extensions: vec!["bib".into()],
                },
                label_id: "home-merge".into(),
                label: offer.title,
                help: work.words.get("merge-lists-help"),
                line: None,
                batch: None,
            })))
        }),
        run: |work, change| match change {
            ReadMerge { path } => Some(work.read_merge(path.into())),
            DropFiles { paths } => {
                let [path] = paths.as_slice() else { return None };
                let file = Path::new(path);
                (merge::bibliography(file) && file.is_file() && work.merge_library().is_ok())
                    .then(|| work.read_merge(file.into()))
            }
            _ => None,
        },
    }),
};

use crate::home::{Target, library::merge};
use std::path::Path;

use crate::{
    home::Work,
    request::{BibRequest, MergeChoice},
    write::bibtools::BibResult,
};
use ibis_core::contract::home::HomeResult;
use merge::{Selection, bibliography};
use std::{path::PathBuf, sync::Arc};
impl Work {
    pub(crate) fn read_merge(&self, other: PathBuf) -> Result<HomeResult, String> {
        if !other.is_absolute() || !bibliography(&other) {
            return Err(self.words.get("home-merge-bib"));
        }
        let path = self.merge_library()?;
        let other = PathBuf::from(crate::chosen::file(&other).map_err(|error| self.words.error(error))?);
        let stop = self.cancel.clone();
        if other == path
            || matches!(
                ibis_sources::zotero_local::closed::same_local_file(
                    &path,
                    &other,
                    Arc::new(move || stop.is_cancelled()),
                    ibis_sources::document::READ_BUDGET,
                ),
                Ok(Some(true))
            )
        {
            return Err(self.words.get("home-merge-same"));
        }
        self.review_lists(Selection::new(path, other, Work::review_lists), false, false)
    }
    fn review_lists(&self, selection: Selection, apply: bool, changed: bool) -> Result<HomeResult, String> {
        let _speaking = crate::catalogue::speak(self.words.0);
        let ids = |take| {
            selection
                .choices
                .iter()
                .filter_map(|(&id, &chosen)| (chosen == take).then_some(MergeChoice::Id(id)))
                .collect()
        };
        let mut request = BibRequest::Merge {
            path: selection.path.clone(),
            other: selection.other.clone(),
            documents: selection.document.iter().cloned().collect(),
            change_text: selection.document.is_some(),
            revision: selection.inputs.clone(),
            take: ids(true),
            leave: ids(false),
            apply: if apply { selection.confirm.clone() } else { None },
        };
        let run = |request: &BibRequest| {
            self.engine
                .bib(request, &self.cancel)
                .map_err(|error| self.words.error(error))
        };
        let mut result = run(&request)?;
        // A cheap tick invalidates the old write token. Derive a new one
        // only after checking the original inputs and the exact displayed choices.
        if apply
            && selection.confirm.is_none()
            && let BibResult::Preview(change) = &result
            && let (Some(review), Some(card)) = (&change.review, &selection.card)
            && review.can_apply
            && review
                .lines
                .iter()
                .map(|line| (line.id.to_string(), line.taken, &line.window_label))
                .eq(card.rows.iter().filter_map(|row| {
                    let tick = row.tick?;
                    Some((row.id.clone(), tick.on, row.title.as_ref()?))
                }))
            && let BibRequest::Merge { apply, .. } = &mut request
        {
            *apply = Some(change.changes.confirm.clone());
            result = run(&request)?;
        }
        match result {
            BibResult::Preview(change) => self.show_merge(selection, change, changed || apply),
            BibResult::Refused {
                refreshed: Some(fresh), ..
            } => {
                // Even the meaning of a line number may have changed. Start
                // with the defaults and require a fresh choice of text.
                let fresh_selection = Selection::new(selection.path, selection.other, Work::review_lists);
                if selection.document.is_some() {
                    self.review_lists(fresh_selection, false, true)
                } else {
                    self.show_merge(fresh_selection, *fresh, true)
                }
            }
            BibResult::Refused {
                refusal,
                message,
                line,
                files,
                pdfs,
                ..
            } => Err(message.unwrap_or_else(|| self.words.refused(refusal, line, &files, &pdfs))),
            BibResult::Applied(change) => Ok(self.merge_receipt(selection, change)),
            _ => Err(self.words.get("picker-native-request-failed")),
        }
    }
}
