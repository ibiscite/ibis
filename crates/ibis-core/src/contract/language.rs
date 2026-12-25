//! The interface languages Ibis speaks: the one list.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which way a language's lines run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Direction {
    LeftToRight,
    RightToLeft,
}

/// Whether a person fluent in the language has reviewed its catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Review {
    /// Drafted by machine translation; Settings says so.
    Machine,
    /// Reviewed by a fluent speaker.
    Reviewed,
}

// One list feeds both the wire language and the Settings preference.
macro_rules! interface_languages {
    ($declare:ident) => {
        $declare! {
            English => "en-US", "English", LeftToRight, Reviewed;
            Arabic => "ar", "العربية", RightToLeft, Machine;
            ChineseSimplified => "zh-Hans", "简体中文", LeftToRight, Machine;
            Spanish => "es", "Español", LeftToRight, Machine;
            Japanese => "ja", "日本語", LeftToRight, Machine;
        }
    };
}
pub(super) use interface_languages;

macro_rules! languages {
    ($($variant:ident => $tag:literal, $name:literal, $direction:ident, $review:ident;)+) => {
        /// A language the interface is written in. The interface language
        /// only: a citation's language stays its style's or locale's own.
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        pub enum Language {
            #[default]
            $(#[serde(rename = $tag)] $variant,)+
        }

        impl Language {
            pub const ALL: [Self; [$($tag),+].len()] = [$(Self::$variant),+];

            /// Its BCP 47 tag, as the catalogue file and the app's `lang` use it.
            pub const fn tag(self) -> &'static str {
                match self { $(Self::$variant => $tag,)+ }
            }

            /// Its name in its own language, as Settings lists it.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)+ }
            }

            pub const fn direction(self) -> Direction {
                match self { $(Self::$variant => Direction::$direction,)+ }
            }

            pub const fn review(self) -> Review {
                match self { $(Self::$variant => Review::$review,)+ }
            }
        }
    };
}

// The first entry is the source every other catalogue follows, and the
// default. The wire tags also name the Fluent files in locales/, which the engine
// bundles, so a change of words leaves this crate as it was.
interface_languages!(languages);

impl Language {
    /// Whether people can have Ibis's interface in it.
    pub const fn offered(self) -> bool {
        matches!(self.review(), Review::Reviewed) || super::Resting::DraftLanguages.offered()
    }

    /// The language Ibis speaks for these preferred tags, best first: the
    /// closest match by full tag and likely subtags, else English. POSIX names
    /// such as `ar_EG.UTF-8` are read as tags; `C` and `POSIX` are skipped.
    pub fn negotiate<'a>(preferred: impl IntoIterator<Item = &'a str>) -> Self {
        Self::closest(preferred, Self::offered)
    }

    /// The language Ibis has words in for a document's own language: what it
    /// writes there, such as a bibliography's heading, is not its interface.
    pub fn of_document(locale: &str) -> Self {
        Self::closest([locale], |_| true)
    }

    fn closest<'a>(preferred: impl IntoIterator<Item = &'a str>, among: fn(Self) -> bool) -> Self {
        let available: Vec<&str> = Self::ALL
            .into_iter()
            .filter(|language| among(*language))
            .map(Self::tag)
            .collect();
        Self::negotiate_among(preferred, &available)
            .and_then(|tag| Self::from_tag(&tag))
            .unwrap_or_default()
    }

    /// The first preferred tag's best match among `available`, as its tag.
    /// Each preferred language is tried in turn, so a person who prefers French,
    /// then German, gets German before English when Ibis has no French.
    pub fn negotiate_among<'a>(preferred: impl IntoIterator<Item = &'a str>, available: &[&str]) -> Option<String> {
        use fluent_langneg::{NegotiationStrategy, negotiate_languages};
        use unic_langid::LanguageIdentifier;
        let available: Vec<LanguageIdentifier> = available.iter().filter_map(|tag| tag.parse().ok()).collect();
        preferred.into_iter().find_map(|tag| {
            let tag = tag.split(['.', '@']).next()?.replace('_', "-");
            // Extensions and private use (`-u-nu-latn`, `-x-…`) say how to
            // format, not which language: match on what comes before them.
            let tag = tag
                .split('-')
                .take_while(|part| part.len() != 1)
                .collect::<Vec<_>>()
                .join("-");
            if tag.is_empty() || tag == "C" || tag == "POSIX" {
                return None;
            }
            let requested: LanguageIdentifier = tag.parse().ok()?;
            negotiate_languages(&[requested], &available, None, NegotiationStrategy::Lookup)
                .first()
                .map(|found| found.to_string())
        })
    }

    /// The language with this exact tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.tag() == tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_language_is_not_offered() {
        for tag in ["ar_EG.UTF-8", "zh-Hans-CN", "es", "ja-JP"] {
            assert_eq!(Language::negotiate([tag]), Language::English, "{tag}");
            assert_ne!(Language::of_document(tag), Language::English, "{tag}");
        }
    }

    #[test]
    fn the_system_language_picks_the_first_one_ibis_speaks() {
        let spoken = |tags: &[&str]| Language::closest(tags.iter().copied(), |_| true);
        assert_eq!(spoken(&["fr-FR", "de-AT", "en-GB"]), Language::English);
        assert_eq!(spoken(&["fr", "C", ""]), Language::English);
        assert_eq!(spoken(&["fr-FR", "ar_EG.UTF-8"]), Language::Arabic);
        assert_eq!(spoken(&["zh-Hans-CN-u-nu-latn", "ar"]), Language::ChineseSimplified);
        assert_eq!(spoken(&["ar-x-private", "en"]), Language::Arabic);
        assert_eq!(spoken(&["zh-Hans-US", "en-US"]), Language::ChineseSimplified);
        assert_eq!(spoken(&["zh_CN.UTF-8"]), Language::ChineseSimplified);
        assert_eq!(spoken(&["zh-TW"]), Language::English);
    }

    #[test]
    fn negotiation_respects_script_and_region() {
        let available = ["en-US", "zh-Hans", "zh-Hant", "pt-BR", "pt-PT", "ar", "de", "sr-Cyrl"];
        let pick = |preferred: &[&str]| Language::negotiate_among(preferred.iter().copied(), &available);
        for (preferred, expected) in [
            (&["zh-TW"][..], "zh-Hant"),
            (&["zh-HK"], "zh-Hant"),
            (&["zh-Hant"], "zh-Hant"),
            (&["zh_TW.UTF-8"], "zh-Hant"),
            (&["zh-CN"], "zh-Hans"),
            (&["zh"], "zh-Hans"),
            (&["zh-SG"], "zh-Hans"),
            (&["pt-PT"], "pt-PT"),
            (&["pt"], "pt-BR"),
            (&["ar-EG"], "ar"),
            (&["ar_SA.UTF-8@euro"], "ar"),
            (&["de-AT"], "de"),
            (&["en-GB"], "en-US"),
            (&["sr"], "sr-Cyrl"),
            (&["fr-FR", "de-CH"], "de"),
            (&["C", "POSIX", "", "ar"], "ar"),
        ] {
            assert_eq!(pick(preferred).as_deref(), Some(expected), "{preferred:?}");
        }
        assert_eq!(pick(&["fr", "ja"]), None);
        // Without Portuguese from Portugal, Brazil's is still Portuguese.
        assert_eq!(
            Language::negotiate_among(["pt-PT"], &["en-US", "pt-BR"]).as_deref(),
            Some("pt-BR")
        );
        assert_eq!(
            Language::negotiate_among(["zh-TW"], &["en-US", "zh-Hans"]),
            None,
            "never the other script"
        );
    }
}
