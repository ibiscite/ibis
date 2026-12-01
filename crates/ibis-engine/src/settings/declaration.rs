//! The settings rows that shells render and index.
use crate::catalogue::{self, Language};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub groups: &'static [Group],
}

#[derive(Serialize)]
pub struct Group {
    pub id: &'static str,
    pub title: Option<&'static str>,
    pub rows: &'static [Row],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub search_words: &'static [&'static str],
    pub control: Control,
    pub binding: Binding,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Control {
    Choice {
        options: &'static [OptionLabel],
        default: &'static str,
    },
}

#[derive(Serialize)]
pub struct OptionLabel {
    pub id: &'static str,
    pub label: &'static str,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Binding {
    Preference { key: Preference },
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Preference {
    SearchGlyph,
}

// The same variants define validation, storage ids and the labels in Settings.
macro_rules! search_glyph {
    ($first:ident => ($first_id:literal, $first_label:literal),
     $($variant:ident => ($id:literal, $label:literal)),+ $(,)?) => {
        /// The symbol at the start of the picker's search field.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
        pub enum SearchGlyph {
            #[default]
            #[serde(rename = $first_id)]
            $first,
            $(#[serde(rename = $id)] $variant,)+
        }

        impl SearchGlyph {
            const DEFAULT: Self = Self::$first;
            const OPTIONS: &'static [OptionLabel] = &[
                OptionLabel { id: $first_id, label: $first_label },
                $(OptionLabel { id: $id, label: $label },)+
            ];

            pub const fn id(self) -> &'static str {
                match self {
                    Self::$first => $first_id,
                    $(Self::$variant => $id,)+
                }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                match id {
                    $first_id => Some(Self::$first),
                    $($id => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

search_glyph! {
    Bird => ("bird", "picker-native-search-glyph-bird"),
    Magnifier => ("magnifier", "picker-native-search-glyph-magnifier"),
    None => ("none", "picker-native-search-glyph-none"),
}

impl Preference {
    /// Every preference in the declaration has exactly one row definition.
    pub const fn row(self) -> Row {
        match self {
            Self::SearchGlyph => Row {
                id: "search-glyph",
                label: "picker-native-search-glyph",
                help: "picker-native-search-glyph-help",
                search_words: &["picker-native-search-glyph-words"],
                control: Control::Choice {
                    options: SearchGlyph::OPTIONS,
                    default: SearchGlyph::DEFAULT.id(),
                },
                binding: Binding::Preference { key: self },
            },
        }
    }
}

pub static PAGES: &[Page] = &[Page {
    id: "appearance",
    title: "settings-look",
    groups: &[Group {
        id: "picker",
        title: Some("picker-native-settings-picker"),
        rows: &[Preference::SearchGlyph.row()],
    }],
}];

/// Compile the Fluent IDs used by the declaration for the native clients.
pub fn words(language: Language) -> Result<BTreeMap<&'static str, String>, &'static str> {
    let mut words = BTreeMap::new();
    let mut add = |id: &'static str| -> Result<(), &'static str> {
        let text = catalogue::text_in(language, id, None, &[]).ok_or(id)?;
        words.insert(id, text);
        Ok(())
    };
    for page in PAGES {
        add(page.title)?;
        for group in page.groups {
            if let Some(title) = group.title {
                add(title)?;
            }
            for row in group.rows {
                add(row.label)?;
                add(row.help)?;
                for &id in row.search_words {
                    add(id)?;
                }
                let Control::Choice { options, .. } = row.control;
                for option in options {
                    add(option.label)?;
                }
            }
        }
    }
    Ok(words)
}
