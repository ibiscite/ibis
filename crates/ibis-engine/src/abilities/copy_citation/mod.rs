use super::{Ability, Online, Reads, Run, Takes, window};
use crate::home::Work;
use crate::{outputs, outputs::document_style as style, settings};
use ibis_core::contract::home::{HomeWork::*, *};
use ibis_core::contract::{CitationForm, ItemRef, OutputSpec};
use ibis_core::destination::AppId;

pub(super) static ABILITY: Ability = Ability {
    id: "copy-citation",
    mode: Some("cite"),
    docs: "Copy a citation",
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
        accepts: |input| matches!(input, CopyCitation { .. } | ReviewBibliography { .. }),
        writes: false,
        run: |work, input, saved, _| match input {
            CopyCitation { items, app } => work.copy(items, app, saved),
            ReviewBibliography { items, style, .. } => work.bibliography(items, style, saved),
            _ => Err(work.words.get("home-report-changed")),
        },
    }),
};

impl Work {
    fn copy(&self, items: Vec<ItemRef>, app: Option<String>, saved: &settings::Settings) -> Result<HomeResult, String> {
        self.phase("copy-citation-running")?;
        let app = app.map(|id| AppId {
            system: crate::SYSTEM,
            id,
        });
        let choice = crate::format::choose(saved, app.as_ref());
        let output = if outputs::named(&choice.output).is_some_and(|entry| entry.exports_records || entry.zotero_items)
        {
            OutputSpec::Csl {
                style: outputs::DEFAULT_STYLE.into(),
            }
        } else {
            choice.output
        };
        let count = items.len();
        let citation = self.cite(
            items,
            output,
            CitationForm::Normal,
            saved.portable.citation_locale.clone(),
        )?;
        let copied = citation
            .copy_content(count)
            .ok_or_else(|| self.refused(&citation, "error-bad-input"))?;
        Ok(HomeResult::Copied {
            text: copied.text.to_owned(),
            html: copied.html.map(str::to_owned),
            rtf: copied.rtf.map(str::to_owned),
            message: self.words.get("home-copied"),
        })
    }

    fn bibliography(
        &self,
        items: Vec<ItemRef>,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        self.phase("copy-citation-running")?;
        let count = items.len();
        let citation = self.cite(
            items,
            OutputSpec::Csl {
                style: selected.unwrap_or_else(|| style(saved)),
            },
            CitationForm::BibliographyOnly,
            saved.portable.citation_locale.clone(),
        )?;
        let content = citation
            .copy_content(count)
            .ok_or_else(|| self.refused(&citation, "error-bad-input"))?;
        Ok(HomeResult::Bibliography {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
        })
    }
}
