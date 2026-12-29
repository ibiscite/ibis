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
    for_apps: Some(super::AppTool::Edit {
        name: "propose_edit",
        title: "Propose a reference edit",
        description: "Request one change to an existing literal BibTeX title or four-digit year. Send one request per reference. Only the person can apply it in Ibis.",
        input: || {
            serde_json::json!({
                "type":"object", "properties":{
                    "ref":{"type":"string","description":"The complete checked ref from search."},
                    "field":{"type":"string","enum":["title","year"]},
                    "value":{"type":"string","minLength":1,"maxLength":1024,"description":"Plain text, without TeX commands."}
                },
                "required":["ref","field","value"], "additionalProperties":false
            })
        },
    }),
    run: Run::Fix(&Fix {
        flags: &[
            Flag {
                name: "dois",
                help: "Tidy DOIs, and add ones Crossref finds by exact title and year (online)",
                conflicts: &[],
                set: super::bib::Set::Suggest(crate::Method::CheckIdentifiers),
            },
            Flag {
                name: "names",
                help: "Write authors' full given names where ORCID has them (online)",
                conflicts: &[],
                set: super::bib::Set::Suggest(crate::Method::SuggestNames),
            },
        ],
        offer: Offer::Fields,
        label: "home-review-changes",
        title: "correct-fields-title",
        order: 5,
    }),
};
