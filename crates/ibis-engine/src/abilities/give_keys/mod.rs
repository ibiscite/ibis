use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Flag, Offer},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --missing-keys"),
    id: "give-keys",
    docs: "Give entries without a citation key one in the file's own pattern; until then no library has them",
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
        flags: &[Flag {
            name: "missing-keys",
            help: "Give entries without a citation key one in the file's own pattern; until then no library has them",
            conflicts: &["key-style"],
            field: "missing_keys",
        }],
        offer: Offer::MissingKey,
        label: "home-give-keys",
        title: "give-keys-title",
        order: 4,
        prepare: |request| {
            if let crate::request::BibRequest::Fix { missing_keys, .. } = request {
                *missing_keys = true;
            }
        },
    }),
};
