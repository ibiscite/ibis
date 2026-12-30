use super::{Ability, Online, Reads, Run, Takes, window};
use crate::home::Work;
use crate::picker::links::Links;
use ibis_core::contract::ItemRef;
use ibis_core::contract::home::{HomeWork::*, *};

pub(super) static ABILITY: Ability = Ability {
    id: "open-reference",
    mode: Some("show"),
    docs: "Open a reference",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Window(window::Task {
        accepts: |input| matches!(input, OpenReference { .. }),
        writes: false,
        run: |work, input, _, _| match input {
            OpenReference { item } => work.open_reference(item),
            _ => Err(work.words.get("home-report-changed")),
        },
    }),
};

impl Work {
    fn open_reference(&self, item: ItemRef) -> Result<HomeResult, String> {
        self.phase("home-opening")?;
        let uri = match Links::for_reference(&self.engine, Some(&item), None, &self.cancel).open {
            Some(uri) => Some(uri),
            None => self
                .engine
                .reference_pdf(&item, &self.cancel)
                .map_err(|error| self.words.error(error))?,
        };
        self.cancel.check().map_err(|error| self.words.error(error))?;
        match uri {
            Some(uri) if uri.starts_with("zotero:") => Ok(HomeResult::Open { uri }),
            // Only a PDF on this computer has a file link. When a PDF the library
            // names is not there, the Reader says so and offers the web page.
            uri if uri.as_ref().is_some_and(|uri| uri.starts_with("file:")) || self.engine.names_pdf(&item) => {
                Ok(HomeResult::Read { item })
            }
            Some(uri) => Ok(HomeResult::Open { uri }),
            None => Err(self.words.get("open-reference-missing")),
        }
    }
}
