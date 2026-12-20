//! Placement capabilities and the steps executed by the Word bridges.
use super::FieldsApp;
use serde::{Deserialize, Serialize};

impl FieldsApp {
    /// A Docs named range cannot anchor a citation in a footnote.
    pub fn can_place(self, notes: bool) -> bool {
        match self {
            Self::Word | Self::Libreoffice => true,
            Self::GoogleDocs => !notes,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize)]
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

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WordSelection {
    Caret,
    Range,
    OtherStory,
}

#[derive(Debug, Deserialize)]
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
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum WordInsertion {
    Citation { code: String, footnote: bool },
    Bibliography { code: String, heading: String },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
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
        WordInsertion::Citation { code, footnote } => {
            if !footnote && at.preceding.chars().next_back().is_some_and(needs_space) {
                steps.push(WordStep::InsertText { text: " ".into() });
            }
            steps.push(WordStep::InsertField { code, footnote });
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
            if !heading.trim().is_empty() && !headed {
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

fn needs_space(ch: char) -> bool {
    !ch.is_whitespace()
        && !matches!(
            ch,
            '\u{0002}'..='\u{000e}' | '(' | '[' | '{' | '“' | '‘' | '"' | '\'' | '/' | '–' | '—' | '-'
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
        }
    }

    proptest::proptest! {
        #[test]
        fn each_supported_selection_gets_one_field(before in ".{0,64}", footnote in proptest::bool::ANY, selection in 0..3) {
            let mut place = at(&before);
            place.selection = match selection {
                0 => WordSelection::Caret,
                1 => WordSelection::Range,
                _ => WordSelection::OtherStory,
            };
            let plan = plan_word_placement(&place, WordInsertion::Citation { code: "field".into(), footnote });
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
        ] {
            let steps = plan_word_placement(
                &at(before),
                WordInsertion::Citation {
                    code: "cite".into(),
                    footnote: false,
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
    }
}
