use super::{
    Ability, Online, Reads, Run, Takes,
    window::{Checked, Prepared},
};
use crate::home::{Target, Work};
use std::sync::Arc;

pub(super) static ABILITY: Ability = Ability {
    id: "collect-cited",
    mode: Some("check"),
    docs: "Review the cited items in a Zotero library before creating a collection.",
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

use crate::home::document::report;
use ibis_core::contract::{Fingerprint, LibraryId, home::*};
use std::path::Path;
fn offer(checked: &mut Checked) -> Result<(), String> {
    let (read, document, work) = (checked.read, checked.document, checked.work);
    if read.kind != crate::service::ManuscriptKind::Comments
        && read.complete
        && !read.cites_everything
        && read.citations > 0
        && read.unread_bibliography.is_empty()
    {
        use ibis_core::contract::diagnostics::ZoteroRead;
        let libraries = work.engine.libraries().map_err(|error| work.words.error(error))?;
        for info in libraries.libraries {
            let web = info.zotero_web.is_some();
            let target = info
                .zotero
                .filter(|_| info.zotero_read == Some(ZoteroRead::Live))
                .or_else(|| {
                    info.zotero_web
                        .filter(|_| work.engine.online_actions_enabled())
                        .map(crate::write::zotero::library)
                });
            if info.refresh_error.is_none()
                && let Some(target) = target
            {
                let name = crate::write::zotero::collection_library(target, web, work.words.0);
                checked
                    .actions
                    .push(button(work, document.path.clone(), info.id, name, None));
            }
        }
    }
    Ok(())
}

fn button(work: &Work, path: String, library: LibraryId, name: String, confirm: Option<Fingerprint>) -> Target {
    let (label_id, help) = if confirm.is_some() {
        (
            "collect-cited-collection-create",
            "collect-cited-collection-create-help",
        )
    } else {
        (
            "collect-cited-collection-preview",
            "collect-cited-collection-preview-help",
        )
    };
    let word = |id| work.words.with(id, &[("library", &name)]);
    Target::Prepared(Prepared {
        label_id,
        label: word(label_id),
        help: word(help),
        line: None,
        optional: None,
        form: false,
        writes: confirm.is_some(),
        cancellable: confirm.is_none(),
        run: Arc::new(move |work, _| work.collection(path.clone(), library.clone(), confirm.clone())),
    })
}
impl Work {
    fn collection(
        &self,
        path: String,
        library: ibis_core::contract::LibraryId,
        confirm: Option<ibis_core::contract::Fingerprint>,
    ) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let result = self
            .engine
            .manuscript_collection(Path::new(&path), &library, confirm.as_ref(), &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let undo = result.undo().cloned();
        let name = result.name.clone();
        let HomeResult::Report { mut report } = report(result.summary(self.words.0), vec![], None) else {
            unreachable!()
        };
        if result.confirm.is_some() {
            report
                .actions
                .push(self.action(button(self, path.clone(), library, result.library, result.confirm)));
        }
        report.undo = undo.map(|token| {
            Box::new(UndoOffer {
                change: token,
                label: self.words.with("collect-cited-collection-undo", &[("name", &name)]),
            })
        });
        report.actions.push(self.action(Target::CheckDocument { path }));
        Ok(HomeResult::Report { report })
    }
}

#[cfg(test)]
mod tests;
