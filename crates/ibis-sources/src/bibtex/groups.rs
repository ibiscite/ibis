//! BibDesk's static groups are a plist inside a BibTeX comment. Dynamic
//! groups describe a program-specific query and have no saved membership.
use ibis_core::contract::{Collection, Fingerprint, ItemRef, LibraryId};
use quick_xml::{Reader, events::Event, name::QName};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn read(source: &LibraryId, comments: &[&str], items: &BTreeSet<&str>) -> Vec<Collection> {
    let mut groups = BTreeMap::<String, BTreeSet<ItemRef>>::new();
    for body in comments {
        let Some(plist) = body
            .trim()
            .strip_prefix("BibDesk Static Groups")
            .map(str::trim)
            .and_then(|body| body.strip_prefix('{')?.strip_suffix('}'))
        else {
            continue;
        };
        if plist.len() > 1024 * 1024 {
            continue;
        }
        for (name, keys) in static_groups(plist) {
            let group = groups.entry(name).or_default();
            for key in keys.split(',').map(str::trim).filter(|key| items.contains(key)) {
                group.insert(ItemRef {
                    library: source.clone(),
                    key: format!("record:{key}"),
                });
            }
        }
    }
    groups
        .into_iter()
        .filter(|(_, items)| !items.is_empty())
        .map(|(name, items)| Collection {
            id: ItemRef {
                library: source.clone(),
                key: format!("collection:{}", Fingerprint::of_bytes(name.as_bytes()).as_str()),
            },
            name,
            parent: None,
            items: items.into_iter().collect(),
        })
        .collect()
}

fn static_groups(plist: &str) -> Vec<(String, String)> {
    let mut xml = Reader::from_str(plist);
    let mut groups = Vec::new();
    let mut group = None;
    let mut name = None;
    let mut keys = None;
    while let Ok(event) = xml.read_event() {
        match event {
            Event::Start(tag) if tag.name() == QName("dict") => {
                name = None;
                keys = None;
                group = None;
            }
            Event::Start(tag) if tag.name() == QName("key") => {
                group = xml.read_text(tag.name()).ok();
            }
            Event::Start(tag) if tag.name() == QName("string") => {
                let Ok(text) = xml.read_text(tag.name()) else { break };
                let Ok(text) = quick_xml::escape::unescape(&text) else {
                    continue;
                };
                match group.take().as_deref() {
                    Some("group name") if !text.trim().is_empty() && text.len() <= 1024 => {
                        name = Some(text.into_owned())
                    }
                    Some("keys") => keys = Some(text.into_owned()),
                    _ => {}
                }
            }
            Event::End(tag) if tag.name() == QName("dict") => {
                if let Some(pair) = name.take().zip(keys.take()) {
                    groups.push(pair);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    groups
}
