//! The invocation fixes the source. Only an explicit draft request can
//! fall back to the saved draft. A selection never widens to another list.
use super::*;

impl Job {
    pub(super) fn acknowledge(&mut self, revision: u64, next: &mut Job) -> Option<HomePack> {
        let HomeResult::Pack { pack } = self.state.result.as_ref()? else {
            return None;
        };
        if pack.acknowledge != Some(revision) {
            return None;
        }
        let (handoff, stage) = self.withheld.take()?;
        let _ = stage.keep();
        next.upload = self.upload.take();
        Some(HomePack {
            acknowledge: None,
            handoff: Some(handoff),
            ..pack.clone()
        })
    }
}

impl Work {
    pub(super) fn review_pack(&self, mut pack: HomePack, handoff: HomeHandoff, stage: tempfile::TempDir) -> HomeResult {
        if pack.exclusions.is_empty() {
            let _ = stage.keep();
            pack.handoff = Some(handoff);
        } else {
            pack.acknowledge = Some(self.revision);
            self.progress.update(|job, _| job.withheld = Some((handoff, stage)));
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
                    .then(|| crate::picker::Drafts::beside(&self.settings).load())
                    .flatten()
                    .ok_or_else(|| format!("{}\n{}", self.pack_summary(0, 0), self.words.get("home-no-draft")))?;
                (
                    draft
                        .items
                        .into_iter()
                        .map(|(item, _)| ItemSelector::Id(item))
                        .collect(),
                    None,
                )
            }
            HomePackSource::Document { path } => (Vec::new(), Some(self.document(path)?.path.into())),
            HomePackSource::Draft { items } | HomePackSource::Selection { items } => {
                (items.into_iter().map(ItemSelector::Id).collect(), None)
            }
        })
    }
}
