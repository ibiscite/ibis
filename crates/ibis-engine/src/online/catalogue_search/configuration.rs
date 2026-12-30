//! A device-local choice of a public, anonymous catalogue. Never register its
//! host for other operations, or take an address from the lookup request.
use super::{BNF, EngineError, OnlineService, Source, Url, input};
use ibis_core::citable::PublicUrl;
use ibis_core::contract::{ErrorCode, ErrorReason};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LabCatalogue {
    pub name: String,
    pub standard: Standard,
    pub address: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Standard {
    Sru,
    Ckan,
}

pub(super) const CKAN_SEARCH: &str = "/api/3/action/package_search";

pub(crate) fn validate_endpoint(address: &str, owner: OnlineService) -> Result<(), EngineError> {
    let url = Url::parse(address).map_err(|_| input())?;
    let host = url.host_str().ok_or_else(input)?;
    if address.len() > 512
        || !address.starts_with("https://")
        || PublicUrl::new(address).is_none()
        || url.port().is_some()
        || address.contains(['@', '?', '#', '%'])
        || host.ends_with('.')
        || owner == OnlineService::Bnf && host != "bnf.fr" && !host.ends_with(".bnf.fr")
        || !url
            .path()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._~".contains(&b))
        || url.as_str().trim_end_matches('/') != address.trim_end_matches('/')
        || super::super::catalogues().any(|source| source.hosts.contains(&host) && source.switch() != Some(owner))
    {
        return Err(input());
    }
    Ok(())
}

impl LabCatalogue {
    pub(crate) fn from_address(address: &str) -> Result<Self, EngineError> {
        let name = Url::parse(address)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .ok_or_else(input)?;
        let standard = if address.ends_with(CKAN_SEARCH) {
            Standard::Ckan
        } else {
            Standard::Sru
        };
        let catalogue = Self {
            name,
            standard,
            address: address.to_owned(),
        };
        catalogue.validate()?;
        Ok(catalogue)
    }

    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        if self.name.is_empty()
            || self.name.len() > 120
            || self.name.trim() != self.name
            || !self
                .name
                .chars()
                .all(|c| c.is_alphanumeric() || " .,&'’()-_".contains(c))
            || !self.name.chars().any(char::is_alphanumeric)
            || self.standard == Standard::Ckan && !self.address.ends_with(CKAN_SEARCH)
        {
            return Err(input());
        }
        validate_endpoint(&self.address, OnlineService::Lab)
    }

    pub(crate) fn label(&self) -> String {
        let standard = match self.standard {
            Standard::Sru => "SRU",
            Standard::Ckan => "CKAN",
        };
        format!("{} ({standard}, {})", self.name, self.address)
    }
}

impl Source {
    pub(crate) fn destination(self, engine: &crate::Engine) -> Result<Option<LabCatalogue>, EngineError> {
        if !matches!(self.service, OnlineService::Lab | OnlineService::Bnf) {
            return Ok(None);
        }
        let saved = crate::settings::load(engine.settings_path().ok_or_else(input)?);
        self.configured(&saved.cites().map_err(|_| input())?.device)
    }

    pub(crate) fn configured(self, device: &crate::settings::Device) -> Result<Option<LabCatalogue>, EngineError> {
        match self.service {
            OnlineService::Lab => {
                let lab = device
                    .lab_catalogue
                    .as_ref()
                    .filter(|lab| lab.validate().is_ok())
                    .ok_or_else(|| {
                        EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::LabCatalogueMissing)
                    })?;
                Ok(Some(lab.clone()))
            }
            OnlineService::Bnf => device
                .bnf_endpoint
                .as_ref()
                .map(|address| {
                    validate_endpoint(address, self.service)?;
                    Ok(LabCatalogue {
                        name: BNF.name.into(),
                        standard: Standard::Sru,
                        address: address.clone(),
                    })
                })
                .transpose(),
            _ => Ok(None),
        }
    }
}
