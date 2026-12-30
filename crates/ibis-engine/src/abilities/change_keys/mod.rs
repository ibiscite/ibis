use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Argument, Command, Kind},
};

pub(super) static ABILITY: Ability = Ability {
    id: "change-keys",
    mode: Some("bib fix --key-style"),
    docs: "Change citation keys",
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
        verb: "fix",
        arguments: &[
            Argument {
                name: "key-style",
                field: "keys",
                value: "PATTERN",
                kind: Kind::Choice(&[
                    "author-year-word",
                    "author-year-title",
                    "author-title-year",
                    "author-year",
                    "author-colon-year",
                ]),
                help: "Rename keys that don’t follow PATTERN, such as author-year-word (vale2024paper)",
            },
            Argument {
                name: "document",
                field: "documents",
                value: "MANUSCRIPT",
                kind: Kind::Files,
                help: "With --key-style, report which renamed keys this manuscript cites",
            },
        ],
    }),
};
