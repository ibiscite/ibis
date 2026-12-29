use super::{Ability, Online, Reads, Run, Takes, window::Library};
use crate::home::Work;
use ibis_core::contract::home::{HomeLibraryChange::*, *};

pub(super) static ABILITY: Ability = Ability {
    id: "add-reference",
    mode: Some("add"),
    docs: "Check a typed reference, or review records from files, folders or pasted text before adding them to the selected library.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: Some(super::AppTool::Add {
        name: "add_reference",
        title: "Add a reference",
        description: "mcp-add-description",
        input: || {
            serde_json::json!({
                "type":"object",
                "properties": {
                    "identifier":{"type":"string","description":"DOI, arXiv ID, ISBN or PubMed ID. Needed unless fields is given."},
                    "fields":{"type":"object","description":"Optional CSL-JSON metadata, with a title if no identifier resolves."},
                    "library":{"type":"string","description":"A library id from libraries with can_add. Needed when several have it."}
                },
                "additionalProperties":false
            })
        },
    }),
    run: Run::Library(Library {
        accepts: |change| matches!(change, Save { .. } | ReadIntake { .. }),
        writes: |change| matches!(change, Save { .. }),
        button: None,
        attachment: false,
        run: |work, change| match change {
            Save { draft, library } => Some(work.save_new(draft.clone(), library.clone())),
            ReadIntake { paths, text } => Some(
                intake::Inputs::given(paths.clone(), text.clone())
                    .and_then(|inputs| work.read_intake(inputs, None, Default::default()))
                    .map_err(|err| work.words.error(err)),
            ),
            _ => None,
        },
    }),
};

use crate::{
    home::library::{fields, intake},
    write::WriteProblem,
};
use ibis_core::contract::LibraryId;
impl Work {
    fn save_new(&self, draft: RecordDraft, library: Option<LibraryId>) -> Result<HomeResult, String> {
        let mut form = fields::form(self.words, Some(draft));
        if library.is_none() || library != self.engine.add_library() {
            form.problem = Some(self.words.get("intake-changed"));
            return Ok(HomeResult::RecordProblems { form: Box::new(form) });
        }
        let Some((csl, key)) = fields::checked(&mut form, self.words) else {
            return Ok(HomeResult::RecordProblems { form: Box::new(form) });
        };
        let added = self
            .engine
            .add_destination(&self.settings, library.as_ref())
            .and_then(|to| self.engine.add_new(&self.settings, to, csl.to_map(), key, &self.cancel));
        match added {
            Ok(added) => Ok(self.added(added)),
            Err(error) => {
                let text = self.words.problem(error.clone().into());
                let key = form.fields.iter_mut().find(|field| field.id == fields::KEY);
                match (error.kind(), key) {
                    (WriteProblem::KeyTaken, Some(field)) if !field.value.trim().is_empty() => {
                        field.problem = Some(self.words.get("record-duplicate-key"));
                    }
                    _ => form.problem = Some(text),
                }
                Ok(HomeResult::RecordProblems { form: Box::new(form) })
            }
        }
    }
}
