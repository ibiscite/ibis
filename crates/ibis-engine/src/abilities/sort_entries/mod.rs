use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Offer, flag},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --sort"),
    id: "sort-entries",
    docs: "Sort entries by key",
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
        flags: &[flag!(sort, "sort", "Sort entries by key", &[])],
        offer: Offer::Command,
        label: "sort-entries-title",
        title: "sort-entries-title",
        order: 1,
    }),
};
