use super::{
    Ability, Online, Reads, Run, Takes,
    window::{Checked, Prepared},
};
use crate::authorities::{self, AuthoritiesRequest};
use crate::home::{Target, Work, document};
use ibis_core::contract::home::*;
use std::sync::Arc;

pub(super) static ABILITY: Ability = Ability {
    id: "table-of-authorities",
    mode: Some("authorities"),
    docs: "Table of authorities",
    help: include_str!("help.md"),
    reads: Reads::Nothing,
    takes: &[Takes::Document],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Document(offer),
};

fn offer(checked: &mut Checked) -> Result<(), String> {
    // Without the paper's own list, the keys could name other works.
    if checked.read.kind != crate::service::ManuscriptKind::Comments && checked.read.unread_bibliography.is_empty() {
        let path = checked.document.path.clone();
        // Only a document that cites a case, a statute or the like has use for one.
        let request = AuthoritiesRequest {
            document: path.clone().into(),
            output: None,
        };
        if !authorities::answer(&checked.work.engine, request, &checked.work.cancel)
            .is_ok_and(|read| !read.data.authorities.is_empty())
        {
            return Ok(());
        }
        let words = checked.work.words;
        checked.actions.push(Target::Prepared(Prepared {
            label_id: "table-of-authorities-title",
            label: ABILITY.offer(words).title,
            help: words.get("table-of-authorities-help"),
            line: None,
            optional: Some(path.clone()),
            form: false,
            writes: false,
            cancellable: true,
            run: Arc::new(move |work, _| show(work, &path)),
        }));
    }
    Ok(())
}

fn show(work: &Work, path: &str) -> Result<HomeResult, String> {
    let document = work.standing(path)?;
    let request = AuthoritiesRequest {
        document: document.path.into(),
        output: None,
    };
    let words = work.words;
    let read = authorities::answer(&work.engine, request, &work.cancel)
        .map_err(|error| words.error(error))?
        .data;
    let text = read
        .table(words.0, |s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .join("\n");
    let mut report = document::plain_report(
        words.get(if read.paragraphs {
            "table-of-authorities-paragraphs"
        } else {
            "table-of-authorities-lines"
        }),
        vec![],
    );
    report.card = Some(work.text_card(
        ABILITY.offer(words).title,
        text.clone(),
        CardAsk::Save {
            file: HomeSave {
                basename: format!("{}-authorities", document.name),
                extension: "txt".into(),
            },
            help: words.get("table-of-authorities-save"),
        },
    )?);
    report.actions.push(HomeAction {
        label_id: "table-of-authorities-copy".into(),
        label: words.get("table-of-authorities-copy"),
        help: words.get("table-of-authorities-copy-help"),
        line: None,
        batch: None,
        target: HomeTarget::CopyText {
            text,
            message: words.get("table-of-authorities-copied"),
        },
    });
    Ok(HomeResult::Report { report })
}

#[cfg(test)]
mod tests;
