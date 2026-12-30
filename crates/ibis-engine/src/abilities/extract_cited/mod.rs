use super::{
    Ability, Online, Reads, Run, Takes,
    bib::{Argument, Command, Kind},
};

pub(super) static ABILITY: Ability = Ability {
    id: "extract-cited",
    mode: Some("bib export --from"),
    docs: "Extract cited references",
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
        verb: "extract",
        arguments: &[Argument {
            name: "from",
            field: "path",
            value: "BIB_FILE",
            kind: Kind::Source,
            help: "Take the references from this .bib file instead of the open libraries",
        }],
    }),
};
