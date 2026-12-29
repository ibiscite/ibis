use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Flag, Offer},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --free-pdfs"),
    id: "free-pdfs",
    docs: "Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online)",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::Nothing,
    takes: &[Takes::Library],
    asks: &[],
    offer_if: None,
    online: Online::Settings(&[ibis_core::contract::settings::OnlineService::Unpaywall]),
    lookup: None,
    for_apps: None,
    run: Run::Fix(&Fix {
        flags: &[Flag {
            name: "free-pdfs",
            help: "Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online)",
            conflicts: &["key-style", "rename-files"],
            field: "pdfs",
        }],
        offer: Offer::MissingPdf,
        label: "home-free-pdfs",
        title: "free-pdfs-title",
        order: 3,
        prepare: |request| {
            if let crate::request::BibRequest::Fix { pdfs, .. } = request {
                *pdfs = true;
            }
        },
    }),
};
