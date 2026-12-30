use super::{
    Ability, Online, Reads, Run, Takes,
    window::{Checked, Prepared},
};
use crate::home::{Target, Work};
use std::sync::Arc;

pub(super) static ABILITY: Ability = Ability {
    id: "repair-key",
    mode: Some("check"),
    docs: "Review a single unambiguous key correction on its manuscript line before applying it.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Document(offer),
};

use crate::{CheckResult, DocumentProblem, Finding, chosen::Chosen, home::document::excerpt};
use ibis_core::contract::{Fingerprint, Snapshot, home::*};
use std::path::Path;

fn offer(checked: &mut Checked) -> Result<(), String> {
    let Some(snapshot) = checked.snapshot else {
        return Ok(());
    };
    let mut previews = std::collections::HashMap::new();
    let manuscript = std::cell::OnceCell::new();
    let work = checked.work;
    for (index, finding) in checked.read.findings.iter().enumerate() {
        if !matches!(finding.problem, DocumentProblem::Missing | DocumentProblem::Renamed) {
            continue;
        }
        let (Some(place), Some(key)) = (finding.place, finding.key.as_ref()) else {
            continue;
        };
        let fix = previews
            .entry((place.line, key))
            .or_insert_with(|| work.rename_fix(&manuscript, checked.document, finding, snapshot));
        if let Some(fix) = fix {
            let fix = fix.clone();
            checked.fixes.insert(
                index,
                Target::Prepared(Prepared {
                    label_id: "repair-key-fix-rename",
                    label: work.words.with("repair-key-fix-rename", &[("key", &fix.to)]),
                    help: work
                        .words
                        .with("repair-key-fix-rename-help", &[("from", &fix.from), ("to", &fix.to)]),
                    line: Some(fix.shown.clone()),
                    optional: None,
                    form: false,
                    writes: true,
                    cancellable: true,
                    run: Arc::new(move |work, _| work.rename_key(fix.clone())),
                }),
            );
        }
    }
    Ok(())
}
/// Write `to` for `from` on `line` of the manuscript `original` names.
#[derive(Clone, Debug, PartialEq)]
struct Rename {
    pub problem: crate::DocumentProblem,
    pub path: String,
    pub line: usize,
    pub from: String,
    pub to: String,
    pub shown: HomeLineChange,
    pub original: Fingerprint,
    pub work: Fingerprint,
}

impl Work {
    /// A finding's rename fix, written with its undo, then the document checked again.
    fn rename_key(&self, rename: Rename) -> Result<HomeResult, String> {
        let document = self.known(Chosen::saved(Path::new(&rename.path)))?;
        let check = self
            .engine
            .check_with_links(Path::new(&document.path), &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let changed = || self.words.get("home-report-changed");
        let (CheckResult::Checked(checked), Some(online)) = (check.result, check.online) else {
            return Err(changed());
        };
        if !checked.read.unread_bibliography.is_empty()
            || !checked.read.findings.iter().any(|finding| {
                finding.problem == rename.problem
                    && finding.place.is_some_and(|place| place.line == rename.line)
                    && finding.key.as_ref() == Some(&rename.from)
                    && Self::correction(finding, &online.snapshot) == Some((&rename.to, &rename.work))
            })
        {
            return Err(changed());
        }
        self.engine
            .project_store()
            .and_then(|store| {
                crate::write::manuscript::rename_key(
                    &store,
                    Path::new(&document.path),
                    rename.line,
                    &rename.from,
                    &rename.to,
                    &rename.original,
                    &self.cancel,
                )
            })
            .map_err(|error| self.words.error(error.into()))?;
        self.written(document)
    }
}
impl Work {
    fn correction<'a>(finding: &'a Finding, snapshot: &'a Snapshot) -> Option<(&'a str, &'a Fingerprint)> {
        let to = match finding.problem {
            DocumentProblem::Renamed => finding.current.as_deref()?,
            DocumentProblem::Missing => {
                let help = finding.help.as_ref()?;
                let [near] = help.near_keys.as_slice() else {
                    return None;
                };
                if help.candidates.iter().any(|work| work.key.as_ref() != Some(near)) {
                    return None;
                }
                near.as_str()
            }
            _ => return None,
        };
        let work = snapshot.get(snapshot.unique_key_owner(to)?)?;
        Some((to, &work.fingerprints.full))
    }

    /// A plain-text manuscript's one clear key change: the key the library
    /// renamed it to, or the one library key a missing key is a typo of,
    /// when its words name no other reference.
    fn rename_fix(
        &self,
        manuscript: &std::cell::OnceCell<Option<(String, Fingerprint, crate::write::manuscript::Keys)>>,
        document: &HomeDocument,
        finding: &Finding,
        snapshot: &Snapshot,
    ) -> Option<Rename> {
        let from = finding.key.as_deref()?;
        let (to, work) = Self::correction(finding, snapshot)?;
        let line = finding.place.as_ref()?.line;
        if crate::write::manuscript::target(Path::new(&document.path)).is_err() {
            return None;
        }
        let (text, original, keys) = manuscript
            .get_or_init(|| {
                let text = std::fs::read_to_string(&document.path).ok()?;
                let original = Fingerprint::of_bytes(text.as_bytes());
                let keys = crate::write::manuscript::keys(Path::new(&document.path), &text, &self.cancel)?;
                Some((text, original, keys))
            })
            .as_ref()?;
        let change =
            crate::write::manuscript::renamed(text, keys, keys.line_of(line, from), |key| (key == from).then_some(to))?;
        Some(Rename {
            problem: finding.problem,
            work: work.clone(),
            path: document.path.clone(),
            line,
            from: from.to_owned(),
            shown: HomeLineChange {
                before: excerpt(&text[change.line], change.at, change.replaced),
                after: excerpt(&change.after, change.at, change.written),
            },
            to: to.to_owned(),
            original: original.clone(),
        })
    }
}
