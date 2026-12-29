use super::{Ability, Online, Reads, Run, Takes, window::Library};
use crate::home::Work;
use ibis_core::contract::home::{HomeLibraryChange::*, *};

pub(super) static ABILITY: Ability = Ability {
    id: "attach-pdf",
    mode: Some("add --pdf"),
    docs: "Name an existing PDF in a bibliography entry. Undo removes the link and leaves the file in place.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library, Takes::Entry, Takes::Pdf],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Library(Library {
        accepts: |change| matches!(change, AttachPdf { .. }),
        writes: |_| true,
        button: None,
        attachment: true,
        run: |work, change| {
            let AttachPdf {
                item,
                title,
                author,
                year,
                path,
            } = change
            else {
                return None;
            };
            Some(work.attach_file(
                item.clone(),
                (title.clone(), author.clone(), year.clone()),
                Path::new(path),
            ))
        },
    }),
};

use crate::home::library::{row_title, summary};
use ibis_core::{
    contract::{ItemRef, Record},
    summary::capped,
};
use std::path::Path;
impl Work {
    fn attach_file(&self, item: ItemRef, shown: (String, String, String), path: &Path) -> Result<HomeResult, String> {
        // The list shows a long title or author shortened.
        let is_it = |record: &Record| {
            let (title, author, year) = summary(record);
            (shown.0 == title || shown.0 == row_title(&title, self.words))
                && (shown.1 == author || shown.1 == capped(&author, 240))
                && shown.2 == year
        };
        let undo = self
            .engine
            .attach_pdf(&self.settings, &item, &is_it, path, &self.cancel)
            .map_err(|error| self.words.problem(error.into()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let id = if undo.is_some() {
            "attach-pdf-done"
        } else {
            "attach-pdf-done-already"
        };
        let message = self.words.with(id, &[("file", &name)]);
        Ok(HomeResult::LibraryChanged {
            problem: false,
            message,
            undo: undo.and_then(|undo| self.undoable(&undo)),
            items: vec![item],
        })
    }
}
