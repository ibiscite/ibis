//! The invocation fixes the source. Only an explicit draft request can
//! fall back to the saved draft. A selection never widens to another list.
use super::*;

impl Job {
    pub(super) fn acknowledge(&mut self, revision: u64, next: &mut Job, share: bool) -> Option<HomeResult> {
        let offered = match self.state.result.as_ref()? {
            HomeResult::Pack { pack } if !share => pack.acknowledge,
            HomeResult::Share { share: sheet } if share => sheet.acknowledge,
            _ => None,
        };
        if offered != Some(revision) {
            return None;
        }
        next.upload = self.upload.take();
        self.withheld.take()
    }
}

impl Work {
    pub(super) fn review(&self, mut result: HomeResult) -> HomeResult {
        let complete = match &result {
            HomeResult::Pack { pack } => pack.exclusions.is_empty(),
            HomeResult::Share { share } => share.exclusions.is_empty(),
            _ => unreachable!(),
        };
        if complete {
            return result;
        }
        self.progress.update(|job, _| job.withheld = Some(result.clone()));
        match &mut result {
            HomeResult::Pack { pack } => {
                pack.acknowledge = Some(self.revision);
                pack.handoff = None;
            }
            HomeResult::Share { share } => {
                share.acknowledge = Some(self.revision);
                share.handoff = None;
            }
            _ => unreachable!(),
        }
        result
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
    ) -> Result<(Vec<ibis_core::contract::ItemRef>, Option<PathBuf>), String> {
        Ok(match source {
            HomePackSource::Shown { .. } => (self.listed()?, None),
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
                    items.push(self.locate(&snapshot, &kept.item, Some(&kept.work))?);
                }
                (items, None)
            }
            HomePackSource::CheckedDocument { path } | HomePackSource::Document { path } => {
                (Vec::new(), Some(self.standing(&path)?.path.into()))
            }
            HomePackSource::Draft { items } | HomePackSource::Selection { items } => (items, None),
        })
    }
}
