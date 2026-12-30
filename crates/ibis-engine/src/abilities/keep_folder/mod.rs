use super::{Ability, Online, Reads, Run, Takes};

pub(super) static ABILITY: Ability = Ability {
    id: "keep-folder",
    mode: Some("sources keep"),
    docs: "Keep a folder of PDFs",
    help: include_str!("help.md"),
    reads: Reads::Nothing,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Folder(crate::Engine::keep_folder),
};
