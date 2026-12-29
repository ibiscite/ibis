use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Flag, Offer},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --dois --names"),
    id: "correct-fields",
    docs: "Tidy DOIs, and add ones Crossref finds by exact title and year (online)",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::Nothing,
    takes: &[Takes::Library],
    asks: &[],
    offer_if: None,
    online: Online::Settings(&[
        ibis_core::contract::settings::OnlineService::Crossref,
        ibis_core::contract::settings::OnlineService::Orcid,
    ]),
    lookup: None,
    for_apps: None,
    run: Run::Fix(&Fix {
        flags: &[
            Flag {
                name: "dois",
                help: "Tidy DOIs, and add ones Crossref finds by exact title and year (online)",
                conflicts: &[],
                field: "",
            },
            Flag {
                name: "names",
                help: "Write authors' full given names where ORCID has them (online)",
                conflicts: &[],
                field: "",
            },
        ],
        offer: Offer::Fields,
        label: "home-review-changes",
        title: "correct-fields-title",
        order: 5,
        prepare: |_| {},
    }),
};
