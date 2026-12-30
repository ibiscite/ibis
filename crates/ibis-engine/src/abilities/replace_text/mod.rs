use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Argument, Command, Kind},
};

pub(super) static ABILITY: Ability = Ability {
    id: "replace-text",
    mode: Some("bib replace"),
    docs: "Find and replace text in chosen fields",
    help: include_str!("help.md"),
    reads: Reads::Nothing,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Bib(&Command {
        about: None,
        after: None,
        verb: "replace",
        arguments: &[
            Argument {
                name: "find",
                field: "find",
                value: "REGEX",
                kind: Kind::Text,
                help: "The regular expression to find",
            },
            Argument {
                name: "replace",
                field: "replace",
                value: "TEXT",
                kind: Kind::Text,
                help: "The replacement; $1 names a group",
            },
            Argument {
                name: "field",
                field: "fields",
                value: "FIELD",
                kind: Kind::Repeated,
                help: "A field to change, such as journal; repeat for more",
            },
        ],
    }),
};
