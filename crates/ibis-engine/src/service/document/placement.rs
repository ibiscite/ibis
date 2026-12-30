//! Where citations and bibliographies go in Word, Writer and Google Docs. Each
//! editor measures what stands around a place and carries out the steps that
//! come back in order. What to space, move or delete is decided only here.
use super::fields::Field;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What an editor asks before it puts something new at the selection.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacementRequest {
    pub at: Box<WordPlacement>,
    pub insert: WordInsertion,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlacementResult {
    /// Absent when nothing can be put at the selection.
    #[serde(default)]
    pub steps: Option<Vec<WordStep>>,
}

pub fn plan_placement(request: PlacementRequest) -> PlacementResult {
    PlacementResult {
        steps: plan_word_placement(&request.at, request.insert),
    }
}

/// A citation in the text, or all the citations that would leave one note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CitationPlace {
    /// The fields' ids, in the order they read.
    pub ids: Vec<String>,
    /// The text before the citation, or before its note's reference mark, in
    /// the same paragraph. The last two characters are enough. U+0002 stands
    /// for a note's reference mark.
    pub before: String,
    /// How many footnotes stand before it in the document.
    pub notes_before: u32,
    /// What the note says outside these citations. Absent in the text, and
    /// for a note that holds anything but text and these citations, or whose
    /// own words an editor cannot tell from them: such a note stays.
    #[serde(default)]
    pub outside: Option<String>,
}

/// One move. The field keeps its code and the text it shows; the answer's edits
/// then rewrite it unless a person changed its wording.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum MoveStep {
    /// Into a new footnote where the citation stands, taking away the text
    /// `remove` right before it.
    ToNote { id: String, remove: String },
    /// To where their note's reference mark stands, each after its `before`
    /// text. The note and its mark go.
    ToText { citations: Vec<SpacedCitation> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpacedCitation {
    pub before: String,
    pub id: String,
}

/// Plans a restyle between in-text and note styles. Citations come out of notes
/// spaced as new ones are, `raised` numbers right after their word. A space goes with one into its note only where coming
/// back puts it again.
/// A citation in a note that says anything else stays in its sentence.
pub(super) fn plan_moves(notes: bool, raised: bool, places: &[CitationPlace]) -> Vec<MoveStep> {
    places
        .iter()
        .rev()
        .filter_map(|place| {
            if notes {
                let mut before = place.before.chars();
                let space = before.next_back().filter(|ch| *ch == ' ');
                let spaced = before.next_back().is_some_and(needs_space);
                return Some(MoveStep::ToNote {
                    id: place.ids.first()?.clone(),
                    remove: space.filter(|_| spaced).map(String::from).unwrap_or_default(),
                });
            }
            let bare = |ch: char| ch.is_whitespace() || matches!(ch, NOTE_MARK | '.' | ',' | ';');
            if place.ids.is_empty() || !place.outside.as_ref().is_some_and(|said| said.chars().all(bare)) {
                return None;
            }
            let mut spaced = !citation_space(&place.before, raised).is_empty();
            let citations = place
                .ids
                .iter()
                .cloned()
                .map(|id| SpacedCitation {
                    before: space(std::mem::replace(&mut spaced, true)).into(),
                    id,
                })
                .collect();
            Some(MoveStep::ToText { citations })
        })
        .collect()
}

/// The number of the note each field is in once `steps` are carried out, 0 in
/// the text. New notes are footnotes; footnotes and endnotes count apart.
pub(super) fn numbers_after(fields: &[Field], places: &[CitationPlace], steps: &[MoveStep]) -> Vec<u32> {
    let mut entering = HashMap::new();
    let mut leaving = HashSet::new();
    for step in steps {
        match step {
            MoveStep::ToNote { id, .. } => {
                let place = places.iter().find(|place| place.ids.first() == Some(id));
                entering.insert(id.as_str(), place.map_or(0, |place| place.notes_before));
            }
            MoveStep::ToText { citations } => leaving.extend(citations.iter().map(|one| one.id.as_str())),
        }
    }
    let mut added = 0;
    let mut gone = BTreeSet::new();
    fields
        .iter()
        .map(|field| {
            if let Some(before) = entering.get(field.id.as_str()) {
                added += 1;
                return before + added;
            }
            if leaving.contains(field.id.as_str()) {
                gone.insert((field.endnote, field.note));
                return 0;
            }
            if field.note == 0 {
                return 0;
            }
            let fewer = gone.iter().filter(|(endnote, _)| *endnote == field.endnote).count();
            let more = if field.endnote { 0 } else { added };
            (field.note + more).saturating_sub(u32::try_from(fewer).unwrap_or(u32::MAX))
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordParagraph {
    pub text: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub outline_level: Option<u8>,
}

impl WordParagraph {
    fn heading_level(&self) -> Option<u8> {
        self.outline_level.filter(|level| (1..=9).contains(level))
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WordSelection {
    Caret,
    Range,
    OtherStory,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordPlacement {
    pub selection: WordSelection,
    pub paragraph: WordParagraph,
    pub previous: Option<WordParagraph>,
    pub next: Option<WordParagraph>,
    /// Headings in document order, identified by their outline levels.
    pub outline: Vec<WordParagraph>,
    /// Text from the caret paragraph's start to the end of the selection.
    pub preceding: String,
    /// The text right after the selection, from an editor that can tell where a
    /// raised number stands there. U+0002 stands for one, as for a note's mark.
    #[serde(default)]
    pub following: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WordInsertion {
    /// `raised` as the answer that formats it says.
    Citation {
        code: String,
        footnote: bool,
        #[serde(default)]
        raised: bool,
    },
    Bibliography {
        code: String,
        heading: String,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum WordStep {
    /// Insert before the current paragraph, leaving it as the insertion point.
    ParagraphBefore {
        text: String,
        style: i16,
    },
    /// Create a following paragraph and move the insertion point into it.
    ParagraphAfter,
    SetStyle {
        id: i16,
    },
    InsertText {
        text: String,
    },
    InsertField {
        code: String,
        footnote: bool,
    },
}

const NORMAL: i16 = -1;

pub fn plan_word_placement(at: &WordPlacement, insert: WordInsertion) -> Option<Vec<WordStep>> {
    if at.selection == WordSelection::OtherStory {
        return None;
    }
    let mut steps = Vec::new();
    match insert {
        WordInsertion::Citation { code, footnote, raised } => {
            let (before, after) = citation_spaces(&at.preceding, &at.following, raised);
            if !footnote && !before.is_empty() {
                steps.push(WordStep::InsertText { text: before.into() });
            }
            steps.push(WordStep::InsertField { code, footnote });
            if !footnote && !after.is_empty() {
                steps.push(WordStep::InsertText { text: after.into() });
            }
        }
        WordInsertion::Bibliography { code, heading } => {
            let own = at.paragraph.text.trim().is_empty();
            let before = if own { at.previous.as_ref() } else { Some(&at.paragraph) };
            if !own {
                steps.push(WordStep::ParagraphAfter);
            }
            let is_title = |paragraph: &WordParagraph| {
                paragraph.heading_level().is_some()
                    && paragraph.text.trim().to_lowercase() == heading.trim().to_lowercase()
            };
            let headed = before.is_some_and(is_title) || at.outline.iter().any(is_title);
            let mut code = code;
            if !heading.trim().is_empty() && !headed {
                code = super::with_heading(&code, &heading);
                if before.is_some_and(|paragraph| !paragraph.text.trim().is_empty()) {
                    steps.push(WordStep::ParagraphBefore {
                        text: String::new(),
                        style: NORMAL,
                    });
                }
                let level = at
                    .outline
                    .iter()
                    .filter_map(WordParagraph::heading_level)
                    .min()
                    .unwrap_or(1);
                steps.push(WordStep::ParagraphBefore {
                    text: heading,
                    style: NORMAL - i16::from(level),
                });
            }
            steps.push(WordStep::SetStyle { id: NORMAL });
            steps.push(WordStep::InsertField { code, footnote: false });
        }
    }
    Some(steps)
}

/// What goes on either side of a new citation between the texts `before` and
/// `after`. Only two raised numbers need a space after it: a person types on
/// after any other.
pub fn citation_spaces(before: &str, after: &str, raised: bool) -> (&'static str, &'static str) {
    (
        citation_space(before, raised),
        space(raised && after.starts_with(NOTE_MARK)),
    )
}

/// What goes between the text `before` and a new citation in the same line.
/// `raised` numbers stand right after their word, but two of them side by
/// side would read as one.
fn citation_space(before: &str, raised: bool) -> &'static str {
    space(if raised {
        before.ends_with(NOTE_MARK)
    } else {
        before.chars().next_back().is_some_and(needs_space)
    })
}

fn space(needed: bool) -> &'static str {
    if needed { " " } else { "" }
}

/// How Word's text shows a note's reference mark. Every app also says it after a
/// raised citation, which the text alone can't tell from a year or "CO2".
const NOTE_MARK: char = '\u{2}';

/// Whether a citation right after `ch` needs a space: after a word, another
/// citation or a note's mark, but not after an opening bracket, quote or dash.
fn needs_space(ch: char) -> bool {
    !ch.is_whitespace()
        && !matches!(
            ch,
            '\u{0003}'..='\u{000e}' | '(' | '[' | '{' | '“' | '‘' | '"' | '\'' | '/' | '–' | '—' | '-'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(text: &str, level: Option<u8>) -> WordParagraph {
        WordParagraph {
            text: text.into(),
            style: String::new(),
            outline_level: level,
        }
    }

    fn at(before: &str) -> WordPlacement {
        WordPlacement {
            selection: WordSelection::Caret,
            paragraph: paragraph(before, None),
            previous: None,
            next: None,
            outline: vec![],
            preceding: before.into(),
            following: String::new(),
        }
    }

    fn text_place(id: &str, before: &str) -> CitationPlace {
        CitationPlace {
            ids: vec![id.into()],
            before: before.into(),
            ..CitationPlace::default()
        }
    }

    fn note_place(ids: &[&str], before: &str, outside: &str) -> CitationPlace {
        CitationPlace {
            ids: ids.iter().map(ToString::to_string).collect(),
            before: before.into(),
            notes_before: 0,
            outside: Some(outside.into()),
        }
    }

    fn to_text(citations: &[(&str, &str)]) -> MoveStep {
        MoveStep::ToText {
            citations: citations
                .iter()
                .map(|(before, id)| SpacedCitation {
                    before: (*before).into(),
                    id: (*id).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn two_raised_numbers_never_read_as_one() {
        assert_eq!(citation_space("dusk1\u{2}", true), " ");
        assert_eq!(citation_space("dusk.\u{2}", true), " ");
        // The app says where a raised number ends: the text alone can't.
        for before in ["", "dusk", "in 2024", "CO2", "COVID-19", "dusk1 "] {
            assert_eq!(citation_space(before, true), "", "{before}");
        }
    }

    #[test]
    fn two_raised_numbers_stay_apart_on_either_side() {
        assert_eq!(citation_spaces("dusk", "\u{2}", true), ("", " "));
        assert_eq!(citation_spaces("dusk\u{2}", "\u{2}", true), (" ", " "));
        assert_eq!(citation_spaces("dusk", " and", true), ("", ""));
        assert_eq!(citation_spaces("dusk", "\u{2}", false), (" ", ""));
    }

    #[test]
    fn a_raised_number_stands_right_after_its_word() {
        let steps = |raised| {
            let insert = WordInsertion::Citation {
                code: "cite".into(),
                footnote: false,
                raised,
            };
            plan_word_placement(&at("Marsh maps were redrawn."), insert).map(|steps| steps.len())
        };
        assert_eq!(steps(true), Some(1));
        assert_eq!(steps(false), Some(2));
        let mut before_another = at("Marsh maps were redrawn.");
        before_another.following = "\u{2}".into();
        let insert = |footnote| WordInsertion::Citation {
            code: "cite".into(),
            footnote,
            raised: true,
        };
        let steps_before_another = plan_word_placement(&before_another, insert(false)).unwrap();
        assert_eq!(
            steps_before_another.last(),
            Some(&WordStep::InsertText { text: " ".into() })
        );
        assert_eq!(
            plan_word_placement(&before_another, insert(true)).map(|steps| steps.len()),
            Some(1)
        );
        // The same when it comes out of a note, but never against another number.
        let places = [
            note_place(&["n1.1", "n1.2"], "redrawn.", "\u{2} "),
            note_place(&["n2.1"], "redrawn.\u{2}", "\u{2} "),
        ];
        assert_eq!(
            plan_moves(false, true, &places),
            [to_text(&[(" ", "n2.1")]), to_text(&[("", "n1.1"), (" ", "n1.2")])]
        );
    }

    #[test]
    fn note_numbers_follow_the_moves() {
        let field = |id: &str, note: u32| Field {
            id: id.into(),
            code: String::new(),
            text: String::new(),
            note,
            endnote: id.starts_with('e'),
            fixed: false,
            held: false,
            set: None,
        };
        let after = |notes, fields: &[Field], places: &[CitationPlace]| {
            numbers_after(fields, places, &plan_moves(notes, false, places))
        };
        // A note without a citation stands between the two that go into notes.
        let mut places = [text_place("b1", "a "), text_place("b2", "b ")];
        places[1].notes_before = 2;
        let fields = [
            field("b1", 0),
            field("n2.1", 2),
            field("e1.1", 1),
            field("b2", 0),
            field("n3.1", 3),
        ];
        assert_eq!(after(true, &fields, &places), [1, 3, 1, 4, 5]);
        // Of these the first note goes, the second says something and stays.
        let places = [
            note_place(&["n1.1", "n1.2"], "a", "\u{2} "),
            note_place(&["n2.1"], "b", "\u{2} See "),
            note_place(&["e1.1"], "c", "\u{2} "),
        ];
        let fields = [
            field("n1.1", 1),
            field("n1.2", 1),
            field("n2.1", 2),
            field("e1.1", 1),
            field("e2.1", 2),
            field("n4.1", 4),
        ];
        assert_eq!(after(false, &fields, &places), [0, 0, 1, 0, 1, 3]);
    }

    #[test]
    fn a_note_goes_with_its_citations_only_when_it_says_nothing_else() {
        for (outside, goes) in [
            ("", true),
            ("\u{2} ; .", true),
            ("\u{2} See , p. 4", false),
            ("\u{2} (Vale, 2024)", false),
        ] {
            let steps = plan_moves(false, false, &[note_place(&["n1.1", "n1.2"], "text", outside)]);
            let expected = to_text(&[(" ", "n1.1"), (" ", "n1.2")]);
            assert_eq!(steps, if goes { vec![expected] } else { vec![] }, "{outside:?}");
        }
        // One with a picture, or whose words may be a person's, is not vouched for.
        let mut unsure = note_place(&["n1.1"], "text", "\u{2} ");
        unsure.outside = None;
        assert_eq!(plan_moves(false, false, &[unsure]), []);
    }

    #[test]
    fn moves_come_last_first_and_keep_neighbours_apart() {
        let steps = plan_moves(
            true,
            false,
            &[
                text_place("b1", "word "),
                text_place("b2", "word (Vale, 2024) "),
                text_place("b3", "("),
            ],
        );
        let note = |id: &str, remove: &str| MoveStep::ToNote {
            id: id.into(),
            remove: remove.into(),
        };
        assert_eq!(steps, [note("b3", ""), note("b2", " "), note("b1", " ")]);
        let back = plan_moves(
            false,
            false,
            &[
                note_place(&["n1.1"], "word", "\u{2} "),
                note_place(&["n2.1"], "word\u{2}", "\u{2} "),
                note_place(&["n3.1"], "(", "\u{2} "),
            ],
        );
        assert_eq!(
            back,
            [
                to_text(&[("", "n3.1")]),
                to_text(&[(" ", "n2.1")]),
                to_text(&[(" ", "n1.1")])
            ]
        );
    }

    proptest::proptest! {
        /// Coming back puts again what `remove` took, and otherwise spaces the
        /// citation as a new one.
        #[test]
        fn coming_back_spaces_a_citation_as_a_new_one(text in ".{0,16}", gap in "[ (]{0,3}") {
            let before = format!("{text}{gap}");
            let steps = plan_moves(true, false, &[text_place("b1", &before)]);
            let [MoveStep::ToNote { remove, .. }] = steps.as_slice() else { panic!("{steps:?}") };
            let kept = before.strip_suffix(remove.as_str()).unwrap();
            let steps = plan_moves(false, false, &[note_place(&["n1.1"], kept, "\u{2} ")]);
            let [MoveStep::ToText { citations }] = steps.as_slice() else { panic!("{steps:?}") };
            let spaced = kept.chars().next_back().is_some_and(needs_space);
            assert_eq!(citations[0].before, if spaced { " " } else { "" });
            assert!(remove.is_empty() || citations[0].before == *remove);
        }

        #[test]
        fn each_supported_selection_gets_one_field(before in ".{0,64}", footnote in proptest::bool::ANY, selection in 0..3) {
            let mut place = at(&before);
            place.selection = match selection {
                0 => WordSelection::Caret,
                1 => WordSelection::Range,
                _ => WordSelection::OtherStory,
            };
            let plan = plan_word_placement(&place, WordInsertion::Citation { code: "field".into(), footnote, raised: false });
            if place.selection == WordSelection::OtherStory {
                assert!(plan.is_none());
            } else {
                let steps = plan.unwrap();
                let (field, prefix) = steps.split_last().unwrap();
                assert_eq!(field, &WordStep::InsertField { code: "field".into(), footnote });
                assert!(prefix.is_empty() || (!footnote && matches!(prefix, [WordStep::InsertText { text }] if text == " ")));
            }
        }
    }

    #[test]
    fn in_text_space_depends_on_the_character_before_the_caret() {
        for (before, spaced) in [
            ("An example", true),
            ("An example)", true),
            ("An example (", false),
            ("", false),
            ("An example ", false),
            ("An example\u{2}", true),
        ] {
            let steps = plan_word_placement(
                &at(before),
                WordInsertion::Citation {
                    code: "cite".into(),
                    footnote: false,
                    raised: false,
                },
            )
            .unwrap();
            assert_eq!(steps.len(), if spaced { 2 } else { 1 });
        }
    }

    #[test]
    fn bibliography_uses_document_top_level_and_keeps_existing_heading() {
        let mut end = at("End of document.");
        end.outline = vec![paragraph("Part", Some(3)), paragraph("Section", Some(2))];
        let bibliography = || WordInsertion::Bibliography {
            code: "bibliography".into(),
            heading: "References".into(),
        };
        let plan = plan_word_placement(&end, bibliography()).unwrap();
        assert_eq!(
            plan[..3],
            [
                WordStep::ParagraphAfter,
                WordStep::ParagraphBefore {
                    text: String::new(),
                    style: -1
                },
                WordStep::ParagraphBefore {
                    text: "References".into(),
                    style: -3
                },
            ]
        );
        end.paragraph = paragraph("", None);
        end.previous = Some(paragraph(" REFERENCES ", Some(2)));
        assert_eq!(plan_word_placement(&end, bibliography()).unwrap().len(), 2);
        // The list remembers only a heading that came with it.
        let field = |at: &WordPlacement| {
            let code = crate::word::BIBLIOGRAPHY.to_owned();
            let heading = "References".to_owned();
            match plan_word_placement(at, WordInsertion::Bibliography { code, heading })?.pop()? {
                WordStep::InsertField { code, .. } => Some(code.contains(r#""ibisHeading":"References","#)),
                _ => None,
            }
        };
        assert_eq!(field(&end), Some(false));
        end.previous = None;
        end.outline.clear();
        assert_eq!(field(&end), Some(true));
    }
}
