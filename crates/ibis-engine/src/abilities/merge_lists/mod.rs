use super::{Ability, Online, Reads, Run, Takes, window::Library};
use ibis_core::contract::home::HomeLibraryChange::*;

pub(super) static ABILITY: Ability = Ability {
    id: "merge-lists",
    mode: Some("bib merge"),
    docs: "Review the other file against the open bibliography and choose which entries and fields to keep.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Library(Library {
        accepts: |change| matches!(change, ReadMerge { .. } | DropFiles { .. }),
        writes: |_| false,
        button: Some(|work| work.merge_library().ok().map(|_| Target::Merge)),
        attachment: false,
        run: |work, change| match change {
            ReadMerge { path } => Some(work.read_merge(path.into())),
            DropFiles { paths } => {
                let [path] = paths.as_slice() else { return None };
                let file = Path::new(path);
                (merge::bibliography(file) && file.is_file() && work.merge_library().is_ok())
                    .then(|| work.read_merge(file.into()))
            }
            _ => None,
        },
    }),
};

use crate::home::{Target, library::merge};
use std::path::Path;
