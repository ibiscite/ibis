//! A check has one next step. A finding keeps its own revision-bound action.
use super::*;

impl Words {
    pub(super) fn review(self, findings: &[HomeFinding], faults: usize, can_copy: bool) -> HomeReview {
        let action = |kind, key| ReviewAction {
            kind,
            label: self.get(key),
        };
        let recheck = || action(ReviewKind::Recheck, "home-recheck");
        let primary = if faults > 0 {
            action(ReviewKind::ReviewNext, "home-review-next")
        } else if can_copy {
            action(ReviewKind::Bibliography, "session-copy")
        } else {
            recheck()
        };
        let evidence = findings
            .iter()
            .enumerate()
            .map(|(i, finding)| ReviewEvidence {
                previous: i.checked_sub(1).map(|index| ReviewLink {
                    index,
                    label: self.get("home-previous-evidence"),
                }),
                next: (i + 1 < findings.len()).then(|| ReviewLink {
                    index: i + 1,
                    label: self.get("home-next-evidence"),
                }),
                primary: finding
                    .action
                    .as_ref()
                    .filter(|a| matches!(a.target, HomeTarget::Run { .. } | HomeTarget::Change { .. }))
                    .map_or_else(recheck, |fix| ReviewAction {
                        kind: ReviewKind::Finding,
                        label: fix.label.clone(),
                    }),
            })
            .collect();
        HomeReview { primary, evidence }
    }
}
