use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Fix, Flag, Offer},
};

pub(super) static ABILITY: Ability = Ability {
    mode: Some("bib fix --rename-files"),
    id: "rename-files",
    docs: "Rename attached files in the .bib file's folder after their references, such as Author 2026 - Title.pdf",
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
            name: "rename-files",
            help: "Rename attached files in the .bib file's folder after their references, such as Author 2026 - Title.pdf",
            conflicts: &["key-style"],
            field: "files",
        }],
        offer: Offer::Menu,
        label: "home-rename-files",
        title: "rename-files-title",
        order: 2,
        prepare: |request| {
            if let crate::request::BibRequest::Fix { files, .. } = request {
                *files = true;
            }
        },
    }),
};
