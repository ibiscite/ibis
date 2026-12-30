use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Offer, flag},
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
        flags: &[flag!(
            pdfs,
            "free-pdfs",
            "Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online)",
            &["key-style", "rename-files"]
        )],
        offer: Offer::MissingPdf,
        label: "home-free-pdfs",
        title: "free-pdfs-title",
        order: 3,
    }),
};
