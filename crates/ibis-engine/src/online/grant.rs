//! An award number need not identify one grant. Keep the funder associated with
//! each matching award in the search results, outside the work's citation.
use super::{EngineError, OnlineService, input, place};
use ibis_core::contract::Language;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub(crate) struct Grant {
    pub number: String,
    pub funder: Option<String>,
}

impl Grant {
    pub(crate) fn parse(text: &str) -> Result<Self, EngineError> {
        let text = text.trim();
        let text = text.strip_prefix("grant:").unwrap_or(text);
        let (number, funder) = match text.trim().split_once(" funder:") {
            Some((number, id)) => (number.trim(), Some(funder_doi(id).ok_or_else(input)?)),
            None => (text.trim(), None),
        };
        place::may_leave(number)?;
        // A comma begins a second Crossref filter. Never let an arbitrary
        // filter, link, or line of pasted text become part of the request.
        if number.len() > 128
            || number.starts_with("10.13039/")
            || !number.starts_with(char::is_alphanumeric)
            || !number.chars().all(|c| c.is_alphanumeric() || " ./_-()+".contains(c))
            || number.contains("//")
        {
            return Err(input());
        }
        Ok(Self {
            number: number.to_owned(),
            funder,
        })
    }

    /// The works Crossref lists for it, and how many it couldn't place.
    #[allow(dead_code, reason = "abilities stand on it, and any of them can go")]
    pub(crate) fn works(&self, http: &super::http::Http) -> Result<super::lookup_crossref::Granted, EngineError> {
        super::lookup_crossref::by_grant(http, self)
    }

    /// The very same filter goes on the consent screen and in the request.
    pub(crate) fn filter(&self) -> String {
        let mut filter = format!("award.number:{}", self.number);
        if let Some(doi) = &self.funder {
            filter.push_str(",award.funder:");
            filter.push_str(doi);
        }
        filter
    }
}

pub(crate) fn funder_doi(value: &str) -> Option<String> {
    let suffix = value.strip_prefix("10.13039/")?;
    (!suffix.is_empty() && suffix.len() <= 32 && suffix.bytes().all(|b| b.is_ascii_digit())).then(|| value.to_owned())
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
pub struct GrantMatch {
    pub source: OnlineService,
    pub number: String,
    pub funder: Option<String>,
    pub funder_doi: Option<String>,
}

impl GrantMatch {
    pub(crate) fn line(&self, language: Language) -> String {
        let agency = self.funder.iter().chain(&self.funder_doi).cloned().collect::<Vec<_>>();
        let agency = if agency.is_empty() {
            crate::catalogue::say(language, "online-grant-unknown", &[])
        } else {
            agency.join(" · ")
        };
        format!("Crossref · {} · {agency}", self.number)
    }
}
