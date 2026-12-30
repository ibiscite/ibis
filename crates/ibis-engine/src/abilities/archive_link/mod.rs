//! Look up a snapshot. Publishing needs an explicit request from a person.
use super::{Ability, Answer, Known, Lookup, Online, Reads, Run, Takes};
use crate::health::{Checked, SourceHealth};
use crate::online::{self, Publication, status};
use ibis_core::contract::EngineError;
use ibis_core::contract::settings::OnlineService;
use schemars::JsonSchema;
use serde::Serialize;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "archive-link",
    docs: "Find a Wayback snapshot, or explicitly ask Wayback to save the link.",
    help: include_str!("help.md"),
    after_help: Some("Examples:\n  ibis archive-link https://example.org/lanterns"),
    reads: Reads::Nothing,
    takes: &[Takes::Link],
    asks: &[],
    offer_if: None,
    online: Online::Settings(&[OnlineService::Wayback]),
    lookup: Some(Lookup {
        save_help: "Explicitly allow Wayback to take a public snapshot if none exists.",
        url_help: "The link to find or save a snapshot of",
        title: "Find a Wayback snapshot",
        description: "Find an existing Wayback snapshot for a public URL.",
        output: || schemars::schema_for!(Snapshot).into(),
    }),
    for_apps: Some(super::AppTool::Lookup { name: "archive_link" }),
    run: Run::Plan(run),
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
enum ArchiveStatus {
    Existing,
    NoSnapshot,
    Saved,
    Requested,
    /// The request went out, and no usable answer came back. The page may be public.
    Unknown,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
struct Snapshot {
    status: ArchiveStatus,
    snapshot_url: Option<String>,
    /// The day Wayback captured the snapshot, as YYYY-MM-DD.
    snapshot_date: Option<String>,
}

fn run(known: &Known) -> Result<Checked<Answer>, EngineError> {
    let (link, publish) = known.link.ok_or_else(online::input)?;
    let http = known.online()?;
    let settings = known.engine.online_permission(known.cancel)?;
    let url = http.link_to_name(link)?;
    let (status, capture) = if let Some(capture) = online::closest(&http, &url)? {
        (ArchiveStatus::Existing, Some(capture))
    } else if publish {
        known.cancel.check()?;
        match online::publish(&http, &url)? {
            Publication::Saved(capture) => (ArchiveStatus::Saved, Some(capture)),
            Publication::Requested => (ArchiveStatus::Requested, None),
            Publication::Unknown => (ArchiveStatus::Unknown, None),
        }
    } else {
        (ArchiveStatus::NoSnapshot, None)
    };
    let (snapshot_url, snapshot_date) = capture.map(|c| (c.snapshot.to_string(), c.date.to_string())).unzip();
    let text = if let (Some(snapshot), Some(date)) = (&snapshot_url, &snapshot_date) {
        status::update(settings, |kept| {
            let entry = kept.links.entry(url.to_string()).or_default();
            entry.snapshot_url.clone_from(&snapshot_url);
            entry.snapshot_date.clone_from(&snapshot_date);
        });
        format!("{snapshot} ({date})")
    } else {
        let key = match status {
            ArchiveStatus::Requested => "archive-link-requested",
            ArchiveStatus::Unknown => "archive-link-unknown",
            _ => "archive-link-none",
        };
        known.word(key)
    };
    Ok(Checked {
        source_health: SourceHealth::of([]),
        value: Answer::Open {
            uri: snapshot_url.clone(),
            text,
            data: super::named(&Snapshot {
                status,
                snapshot_url,
                snapshot_date,
            }),
        },
    })
}

#[cfg(test)]
mod tests;
