use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Offer, flag},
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
            flag!(
                journals,
                "journals",
                "Give each journal the spelling the file uses most",
                &[]
            ),
            flag!(
                capitals,
                "protect-capitals",
                "Put capitals a style would lowercase in braces, such as {DNA}",
                &[]
            ),
        ],
        offer: Offer::Menu,
        label: "home-tidy-file",
        title: "tidy-file-title",
        order: 0,
    }),
};
