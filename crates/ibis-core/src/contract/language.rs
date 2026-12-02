//! The interface languages the catalogue is written in.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A language the catalogue is written in. The interface language only: a
/// citation's language stays its style's or locale's own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum Language {
    #[default]
    #[serde(rename = "en-US")]
    English,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "ar")]
    Arabic,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::English, Self::German, Self::Arabic];

    /// Its BCP 47 tag, as the catalogue file and the app's `lang` use it.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::German => "de",
            Self::Arabic => "ar",
        }
    }

    /// The first of the system's preferred languages Ibis speaks, else English.
    pub fn negotiate<'a>(preferred: impl IntoIterator<Item = &'a str>) -> Self {
        preferred
            .into_iter()
            .find_map(|tag| {
                let primary = tag.split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
                Self::ALL
                    .into_iter()
                    .find(|language| language.tag().split('-').next() == Some(primary.as_str()))
            })
            .unwrap_or_default()
    }
}
