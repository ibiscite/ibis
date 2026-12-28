//! Resolve typed document clues against the same index and shorthand as the picker.
use super::{Cancellation, Engine, EngineError, ErrorCode, State, error, shorthand};
use crate::request::SearchRequest;
use ibis_core::{
    citable::CitableFields,
    contract::{ItemRef, LibraryObject, Locator, Record},
    identifier,
    search::{MatchField, SearchScope, year_letter},
    summary::RecordSummary,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

const MAX_CLUES: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CluesRequest {
    /// Contents of the brackets, with any `cite:` marker already removed.
    #[schemars(length(max = 100))]
    pub clues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CluesResult {
    pub clues: Vec<Clue>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum Clue {
    Matched { references: Vec<ClueReference> },
    Invalid { error: ClueError },
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ClueError {
    EmptyReference,
    TooLong,
    TooManyReferences,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ClueReference {
    pub query: String,
    pub locator: Option<Locator>,
    pub prefix: Option<String>,
    pub candidates: Vec<ClueCandidate>,
    /// The first candidate is the one the words name. Never with a year letter,
    /// as in `Moss, 2020a`: only the document's own list settles that.
    pub decided: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClueCandidate {
    pub item: ItemRef,
    /// The library's citation key, where it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub year: Option<String>,
    /// Venue, DOI and the picker's library name when choosing between works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ClueCandidate {
    pub(super) fn of(record: &Record, alternative: Option<&Engine>) -> Self {
        let fields = CitableFields::for_shared_file(record.csl.to_map());
        let summary = RecordSummary::citable(&fields);
        let detail = alternative.map(|engine| {
            let library = engine.picker_library_name(&record.id.library);
            [
                summary.container.as_deref(),
                fields.doi().map(|doi| doi.identifier()),
                library.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
        });
        Self {
            detail,
            item: record.id.clone(),
            key: record.citation_key().ok().flatten().map(str::to_owned),
            title: summary.title,
            authors: summary.authors.into_iter().map(|author| author.name).collect(),
            year: summary.year,
        }
    }
}

impl Engine {
    pub(super) fn clues(&self, request: CluesRequest, cancel: &Cancellation) -> Result<CluesResult, EngineError> {
        if request.clues.len() > MAX_CLUES {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let state = self.state()?;
        let clues = request
            .clues
            .iter()
            .map(|clue| resolve(&state, clue, cancel))
            .collect::<Result<_, _>>()?;
        Ok(CluesResult { clues })
    }
}

pub(super) fn resolve(state: &State, text: &str, cancel: &Cancellation) -> Result<Clue, EngineError> {
    cancel.check()?;
    let invalid = |error| Ok(Clue::Invalid { error });
    if text.len() > 64 * 1024 {
        return invalid(ClueError::TooLong);
    }
    let pieces: Vec<_> = text
        .split(';')
        .map(str::trim)
        .take(crate::MAX_CITATION_ITEMS + 1)
        .collect();
    if pieces.len() > crate::MAX_CITATION_ITEMS {
        return invalid(ClueError::TooManyReferences);
    }
    if pieces.iter().any(|piece| piece.is_empty()) {
        return invalid(ClueError::EmptyReference);
    }
    let references = pieces
        .into_iter()
        .map(|piece| match_reference(state, piece, cancel))
        .collect::<Result<_, _>>()?;
    Ok(Clue::Matched { references })
}

pub(super) fn match_reference(state: &State, text: &str, cancel: &Cancellation) -> Result<ClueReference, EngineError> {
    cancel.check()?;
    let request = SearchRequest {
        display: None,
        context: None,
        query: text.to_owned(),
        limit: 5,
        libraries: None,
        tag: None,
        collection: None,
        interpret_locator: true,
    };
    let read = shorthand::read(state, &request, SearchScope::default(), &[], Default::default(), cancel)?;
    let parsed = read.shorthand.as_ref();
    let query = parsed.map_or(text, |read| read.search.as_str());
    let doi = identifier::public_doi(query).is_some();
    let hits = if let Some((hits, _)) = read.media_hits {
        hits
    } else {
        state
            .index
            .search(query, request.limit, None, &|| cancel.is_cancelled())
            .ok_or_else(|| error(ErrorCode::Cancelled))?
    };
    let mut ranked = hits
        .into_iter()
        .filter(|hit| !doi || hit.matched.contains(&MatchField::Doi))
        .peekable();
    let first = ranked.next();
    // The letter says the document has two such papers, not which this one is.
    let decided = year_letter(query).is_none()
        && first
            .as_ref()
            .is_some_and(|hit| super::decisive(hit.score, hit.partial, hit.typo, ranked.peek().map(|next| next.score)));
    let candidates = first
        .into_iter()
        .chain(ranked)
        .filter_map(|hit| {
            let LibraryObject::Record(record) = &hit.item.object else {
                return None;
            };
            Some(ClueCandidate::of(record, None))
        })
        .collect();
    Ok(ClueReference {
        query: query.to_owned(),
        locator: parsed.and_then(|read| read.locator.as_ref().map(|read| read.locator.clone())),
        prefix: parsed.and_then(|read| read.prefix.clone()),
        candidates,
        decided,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn clues_match_local_records_with_the_picker_locator_and_ranking() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("invented.bib");
        std::fs::write(
            &file,
            r#"
@book{rivera2024, author={Rivera, Ari}, title={Marsh maps}, year={2024}, doi={10.1234/abcd}}
@book{vale2019, author={Vale, Emery}, title={Estuary lanterns}, year={2019}}
@book{quill2019, author={Quill, Sam}, title={Estuary lanterns}, year={2019}}
"#,
        )
        .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        engine.open_file_id(&file, &cancel).unwrap();
        let answer = engine
            .reply(
                crate::Method::Clues,
                &json!({"clues":[
                    "Rivera, marsh maps, p. 42",
                    "https://doi.org/10.1234/ABCD; Vale estuary lanterns, pp. 42-44; Rivera p42",
                    "bananas",
                    "estuary lanterns",
                    "Rivera; ",
                    "10.1234/missing"
                ]}),
                &cancel,
            )
            .unwrap()
            .wire()
            .unwrap()
            .data;
        let results = answer["clues"].as_array().unwrap();
        let one = &results[0]["references"][0];
        assert_eq!(one["query"], "Rivera, marsh maps");
        assert_eq!(one["locator"], json!({"term":"page", "value":"42"}));
        assert_eq!(one["decided"], true);
        assert_eq!(one["candidates"][0]["authors"], json!(["Ari Rivera"]));
        assert_eq!(one["candidates"][0]["year"], "2024");

        let several = results[1]["references"].as_array().unwrap();
        assert_eq!(several.len(), 3);
        assert_eq!(several[0]["candidates"][0]["item"], one["candidates"][0]["item"]);
        assert_eq!(several[1]["candidates"][0]["title"], "Estuary lanterns");
        assert_eq!(several[1]["locator"]["value"], "42-44");
        assert_eq!(several[2]["locator"]["value"], "42");
        for index in [2, 5] {
            assert_eq!(results[index]["references"][0]["candidates"], json!([]));
            assert_eq!(results[index]["references"][0]["decided"], false);
        }
        assert_eq!(results[3]["references"][0]["candidates"].as_array().unwrap().len(), 2);
        assert_eq!(results[3]["references"][0]["decided"], false);
        assert_eq!(results[4], json!({"outcome":"invalid","error":"empty-reference"}));
    }

    /// The letter is the document's: its own list gives it, by title. A key
    /// in the library can have the same letter for the other paper.
    #[test]
    fn a_year_letter_never_picks_a_paper_by_its_key() {
        let folder = tempfile::tempdir().unwrap();
        let engine = |name: &str, text: &str| {
            let file = folder.path().join(name);
            std::fs::write(&file, text).unwrap();
            let engine = Engine::new().unwrap().without_file_watches();
            engine.open_file_id(&file, &Cancellation::default()).unwrap();
            engine
        };
        let lanterns = "@article{moss2020b, author={Moss, Tern}, title={Invented lanterns}, year={2020}}";
        let mirrors = "@article{moss2020a, author={Moss, Tern}, title={Invented mirrors}, year={2020}}";
        let ask = |engine: &Engine, method, params: serde_json::Value| {
            let answer = engine.reply(method, &params, &Cancellation::default()).unwrap();
            answer.wire().unwrap().data
        };
        let both = engine("both.bib", &format!("{lanterns}\n{mirrors}\n"));
        for clue in ["Moss, 2020a", "Moss (2020b)", "Moss 2020a, p. 4", "Moss, 2020a,b"] {
            let found = ask(&both, crate::Method::Clues, json!({"clues":[clue]}));
            let one = &found["clues"][0]["references"][0];
            assert_eq!(one["candidates"].as_array().unwrap().len(), 2, "{clue}: {one}");
            assert_eq!(one["decided"], false, "{clue}");
        }
        // An AI app that searches for the words sees both papers too, and a key is still a key.
        let search = |query: &str| {
            let found = ask(&both, crate::Method::Search, json!({"query":query}));
            found["hits"].as_array().unwrap().len()
        };
        assert_eq!(search("Moss 2020a"), 2);
        assert_eq!(search("moss2020a"), 1);

        // One paper in the library can be either of the document's two.
        let one = engine("one.bib", lanterns);
        let found = ask(
            &one,
            crate::Method::Clues,
            json!({"clues":["Moss, 2020a", "Moss, 2020"]}),
        );
        let decided = |at: usize| found["clues"][at]["references"][0]["decided"].clone();
        assert_eq!((decided(0), decided(1)), (json!(false), json!(true)));
    }
}
