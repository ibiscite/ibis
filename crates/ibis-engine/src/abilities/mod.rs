//! What Ibis can do, one folder each. A folder holds the ability's declaration, its work,
//! its words in every language, its help and its tests. `build.rs` finds the folders, so
//! nothing else names one: the command line and the windows read `ALL`. AI apps get none.
//! To take an ability out, delete its folder.
pub(crate) mod sending;

use crate::health::Checked;
use crate::home::Words;
use crate::service::reading::Marked;
use crate::{Cancellation, Engine};
use ibis_core::contract::ability::{AbilityOffer, ShownRows};
use ibis_core::contract::{EngineError, ErrorCode, Language, LibraryId};

include!(concat!(env!("OUT_DIR"), "/abilities.rs"));

pub struct Ability {
    /// The command, and the name on the wire. Its words start with it.
    pub id: &'static str,
    /// One catalogue line.
    pub docs: &'static str,
    /// Its section in the command line's guide, as Markdown.
    pub help: &'static str,
    pub reads: Reads,
    pub run: Run,
}

/// What it does when it is asked.
pub enum Run {
    /// Lists something.
    Show(fn(&Known) -> Result<Checked<ShownRows>, EngineError>),
    /// Sends a prepared pack to a service, after a person's yes.
    Send(&'static sending::Sends),
}

/// Every service a pack can be sent to.
pub(crate) fn sends() -> impl Iterator<Item = &'static sending::Sends> {
    ALL.iter().filter_map(|ability| match &ability.run {
        Run::Send(sends) => Some(*sends),
        Run::Show(_) => None,
    })
}

/// The libraries an ability works on. A window offers it only for those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    AnyLibrary,
    /// Zotero on this computer, never zotero.org.
    LocalZotero,
}

impl Reads {
    pub(crate) fn allows(self, local_zotero: bool) -> bool {
        self == Self::AnyLibrary || local_zotero
    }
}

/// All an ability can reach. Nothing here writes or goes online.
pub struct Known<'a> {
    engine: &'a Engine,
    words: Words,
    cancel: &'a Cancellation,
}

impl Known<'_> {
    /// One of the ability's words, in the reader's language.
    pub fn word(&self, id: &str) -> String {
        self.words.get(id)
    }

    pub fn word_with(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.words.with(id, args)
    }

    pub fn library_name(&self, library: &LibraryId) -> Option<String> {
        self.engine.picker_library_name(library)
    }

    /// Every mark in the PDFs of the open Zotero libraries, as Zotero has them now.
    pub fn pdf_marks(&self, each: impl FnMut(Marked<'_>)) -> Result<crate::health::SourceHealth, EngineError> {
        self.engine.pdf_marks(self.cancel, each)
    }
}

pub fn find(id: &str) -> Option<&'static Ability> {
    ALL.iter().copied().find(|ability| ability.id == id)
}

impl Ability {
    pub(crate) fn offer(&self, words: Words) -> AbilityOffer {
        AbilityOffer {
            id: self.id.to_owned(),
            title: words.get(&format!("{}-title", self.id)),
        }
    }
}

impl Engine {
    pub(crate) fn ability(
        &self,
        id: &str,
        language: Language,
        cancel: &Cancellation,
    ) -> Result<Checked<ShownRows>, EngineError> {
        let ability = find(id).ok_or(ErrorCode::Usage)?;
        cancel.check()?;
        let Run::Show(run) = &ability.run else {
            return Err(ErrorCode::Usage.into());
        };
        let shown = run(&Known {
            engine: self,
            words: Words(language),
            cancel,
        })?;
        crate::wire::serialized_size(&shown, crate::protocol::MAX_RESULT_BYTES / 2)
            .map_err(|_| ErrorCode::ResourceLimit)?;
        Ok(shown)
    }
}

#[test]
fn an_ability_keeps_everything_about_it_in_its_folder() {
    let folders = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/abilities");
    for ability in ALL {
        let folder = folders.join(ability.id.replace('-', "_"));
        assert!(folder.is_dir(), "{} stands in a folder of another name", ability.id);
        let words = std::fs::read_to_string(folder.join("words/en-US.ftl")).unwrap_or_default();
        for id in crate::catalogue::record::ids(&words) {
            assert!(
                id.starts_with(&format!("{}-", ability.id)),
                "{id} is a word of another part"
            );
        }
        assert!(
            crate::Method::parse(ability.id).is_err(),
            "{} is also a method",
            ability.id
        );
    }
    assert!(find("").is_none());
}
