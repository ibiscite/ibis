use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Flag, Offer},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --journals --protect-capitals"),
    id: "tidy-file",
    docs: "Give each journal the spelling the file uses most",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::Nothing,
    takes: &[Takes::Library],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: None,
    run: Run::Fix(&Fix {
        flags: &[
            Flag {
                name: "journals",
                help: "Give each journal the spelling the file uses most",
                conflicts: &[],
                field: "journals",
            },
            Flag {
                name: "protect-capitals",
                help: "Put capitals a style would lowercase in braces, such as {DNA}",
                conflicts: &[],
                field: "capitals",
            },
        ],
        offer: Offer::Menu,
        label: "home-tidy-file",
        title: "tidy-file-title",
        order: 0,
        prepare: |request| {
            if let crate::request::BibRequest::Fix { journals, capitals, .. } = request {
                *journals = true;
                *capitals = true;
            }
        },
    }),
};
