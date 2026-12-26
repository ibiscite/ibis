//! The invocation fixes the source. Only an explicit draft request can
//! fall back to the saved draft. A selection never widens to another list.
use super::*;
use crate::request::ItemSelector;

impl Job {
    pub(super) fn acknowledge(&mut self, revision: u64, next: &mut Job) -> Option<HomePack> {
        let HomeResult::Pack { pack } = self.state.result.as_ref()? else {
            return None;
        };
        if pack.acknowledge != Some(revision) {
            return None;
        }
        let handoff = self.withheld.take()?;
        next.upload = self.upload.take();
        Some(HomePack {
            acknowledge: None,
            handoff: Some(handoff),
            ..pack.clone()
        })
    }
}

impl Work {
    pub(super) fn review_pack(&self, mut pack: HomePack, handoff: HomeHandoff) -> HomeResult {
        if pack.exclusions.is_empty() {
            pack.handoff = Some(handoff);
        } else {
            pack.acknowledge = Some(self.revision);
            self.progress.update(|job, _| job.withheld = Some(handoff));
        }
        HomeResult::Pack { pack }
    }

    pub(super) fn pack_summary(&self, references: usize, attachments: usize) -> String {
        self.words.counted(
            "home-pack-summary",
            &[("references", references), ("attachments", attachments)],
        )
    }

    /// The references a pack holds: the draft's, a manuscript's or a selection.
    pub(super) fn pack_items(
        &self,
        source: HomePackSource,
        saved: &settings::Settings,
    ) -> Result<(Vec<ItemSelector>, Option<PathBuf>), String> {
        Ok(match source {
            HomePackSource::Draft { items } if items.is_empty() => {
                let (draft, _) = saved
                    .portable
                    .recent_citations()
                    .then(|| crate::picker::Drafts::beside(&self.settings).load(saved.portable.library.as_ref()))
                    .flatten()
                    .ok_or_else(|| format!("{}\n{}", self.pack_summary(0, 0), self.words.get("home-no-draft")))?;
                let snapshot = self.engine.snapshot().map_err(|error| self.words.error(error))?;
                let mut items = Vec::with_capacity(draft.items.len());
                for kept in &draft.items {
                    // A key that names another work now brings none of it along.
                    let item = kept.located(&snapshot);
                    items.push(ItemSelector::Id(
                        item.ok_or_else(|| self.words.error(ErrorCode::NotFound.into()))?,
                    ));
                }
                (items, None)
            }
            HomePackSource::CheckedDocument { path } | HomePackSource::Document { path } => {
                (Vec::new(), Some(self.standing(&path)?.path.into()))
            }
            HomePackSource::Draft { items } | HomePackSource::Selection { items } => {
                (items.into_iter().map(ItemSelector::Id).collect(), None)
            }
        })
    }
}
