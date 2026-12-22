//! A check has one next step. A finding keeps its own revision-bound action.
use super::*;

impl Words {
    pub(super) fn review(self, findings: &[HomeFinding], can_copy: bool) -> HomeReview {
        let action = |kind, key| ReviewAction {
            kind,
            label: self.get(key),
        };
        let recheck = || action(ReviewKind::Recheck, "home-recheck");
        let primary = if !findings.is_empty() {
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
                    .filter(|a| {
                        matches!(
                            a.target,
                            HomeTarget::Add { .. } | HomeTarget::Rename { .. } | HomeTarget::Archive { .. }
                        )
                    })
                    .map_or_else(recheck, |fix| ReviewAction {
                        kind: ReviewKind::Finding,
                        label: fix.label.clone(),
                    }),
            })
            .collect();
        HomeReview { primary, evidence }
    }

    /// History is grouped by writing destination. The combined bibliography
    /// keeps the first occurrence of each work without changing any group.
    pub(super) fn cited_scopes(self, groups: &[HomeCitedGroup]) -> Vec<HomeCitedScope> {
        let mut scopes: Vec<_> = groups
            .iter()
            .map(|group| HomeCitedScope {
                title: group.title.clone(),
                items: group.references.iter().map(|r| r.item.clone()).collect(),
            })
            .collect();
        if scopes.len() > 1 {
            let mut seen = std::collections::HashSet::new();
            let items = scopes
                .iter()
                .flat_map(|scope| &scope.items)
                .filter(|item| seen.insert(*item))
                .cloned()
                .collect();
            scopes.insert(
                0,
                HomeCitedScope {
                    title: self.get("home-cited-all"),
                    items,
                },
            );
        }
        scopes
    }
}
