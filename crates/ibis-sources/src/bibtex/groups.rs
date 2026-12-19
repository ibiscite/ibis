//! Saved JabRef and BibDesk group membership. Dynamic groups describe
//! application-specific queries and have no saved membership.
use ibis_core::contract::{Collection, Fingerprint, ItemRef, LibraryId};
use quick_xml::{Reader, events::Event, name::QName};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Group {
    parent: Option<ItemRef>,
    declared: bool,
    members: BTreeSet<ItemRef>,
}

#[derive(Default)]
pub(super) struct Groups {
    names: BTreeMap<String, Group>,
    bytes: usize,
    pub(super) limited: bool,
}

fn id(source: &LibraryId, name: &str) -> ItemRef {
    ItemRef {
        library: source.clone(),
        key: format!("collection:{}", Fingerprint::of_bytes(name.as_bytes()).as_str()),
    }
}

impl Groups {
    // A short groups field can multiply a long citation key many times.
    fn group(&mut self, name: &str, key_len: usize) -> Option<&mut Group> {
        if name.is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
            return None;
        }
        self.bytes = self.bytes.saturating_add(name.len() + key_len + 256);
        if self.bytes > 64 * 1024 * 1024 {
            self.limited = true;
            return None;
        }
        Some(self.names.entry(name.to_owned()).or_default())
    }

    pub(super) fn add_entry(&mut self, item: &ItemRef, names: &str) {
        for name in names.split([',', ';']).map(str::trim) {
            if let Some(group) = self.group(name, item.key.len()) {
                group.members.insert(item.clone());
            }
            if self.limited {
                break;
            }
        }
    }

    pub(super) fn read_comments(&mut self, source: &LibraryId, comments: &[&str], items: &BTreeSet<&str>) {
        for body in comments {
            let body = body.trim();
            if let Some(meta) = body.strip_prefix("jabref-meta:").map(str::trim)
                && let Some(tree) = meta
                    .strip_prefix("grouping:")
                    .or_else(|| meta.strip_prefix("groupstree:"))
            {
                self.jabref_tree(source, tree, items);
            } else if let Some(plist) = body
                .strip_prefix("BibDesk Static Groups")
                .map(str::trim)
                .and_then(|body| body.strip_prefix('{')?.strip_suffix('}'))
                && plist.len() <= 1024 * 1024
            {
                for (name, keys) in static_groups(plist) {
                    self.add_keys(source, &name, keys.split(','), items);
                }
            }
        }
    }

    fn add_keys<'a>(
        &mut self,
        source: &LibraryId,
        name: &str,
        keys: impl Iterator<Item = &'a str>,
        items: &BTreeSet<&str>,
    ) {
        for key in keys.map(str::trim).filter(|key| items.contains(key)) {
            if let Some(group) = self.group(name, key.len()) {
                group.members.insert(ItemRef {
                    library: source.clone(),
                    key: format!("record:{key}"),
                });
            }
        }
    }

    // StaticGroup stores the hierarchy here and membership on each entry.
    // ExplicitGroup stores the keys after its hierarchy flag in the tree.
    fn jabref_tree(&mut self, source: &LibraryId, tree: &str, items: &BTreeSet<&str>) {
        let mut parents = Vec::new();
        for line in tree.lines() {
            let Some((depth, spec)) = line.trim().split_once(char::is_whitespace) else {
                continue;
            };
            let Ok(depth @ 1..=64) = depth.parse::<usize>() else {
                continue;
            };
            parents.truncate(depth - 1);
            let Some((kind @ ("StaticGroup" | "ExplicitGroup"), fields)) = spec.trim().split_once(':') else {
                continue;
            };
            let mut fields = fields.strip_suffix(';').unwrap_or(fields).split(r"\;");
            let Some(name) = fields.next().map(str::trim) else {
                continue;
            };
            if fields.next().is_none() {
                continue;
            }
            let Some(group) = self.group(name, 0) else { continue };
            // Only the first definition can assign a parent. Repeated
            // names share members and cannot form a parent cycle.
            if !group.declared && parents.len() == depth - 1 {
                group.declared = true;
                group.parent = parents.last().cloned();
                parents.push(id(source, name));
            }
            if kind == "ExplicitGroup" {
                self.add_keys(source, name, fields, items);
            }
        }
    }

    pub(super) fn collections(self, source: &LibraryId) -> Vec<Collection> {
        self.names
            .into_iter()
            .map(|(name, group)| Collection {
                id: id(source, &name),
                name,
                parent: group.parent,
                items: group.members.into_iter().collect(),
            })
            .collect()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jabref_saved_membership_skips_missing_keys_and_does_not_follow_crossref() {
        let library = super::super::load_str(
            &LibraryId::digest(b"invented"),
            r"
@book{volume, title={Book}, groups={Volumes, Volumes}}
@inbook{section, title={Chapter}, crossref={volume}}
@Comment{jabref-meta: groupstree:
0 AllEntriesGroup:;
1 ExplicitGroup:Excerpts\;0\;missing\;section\;;
1 SearchGroup:Query\;0\;title=book\;;
}
",
        );
        let [excerpts, volumes] = &library.collections[..] else {
            panic!("two saved groups")
        };
        assert_eq!(excerpts.name, "Excerpts");
        assert_eq!(excerpts.items.len(), 1);
        assert_eq!(excerpts.items[0].key, "record:section");
        assert_eq!(volumes.items.len(), 1);
        assert_eq!(volumes.items[0].key, "record:volume");
    }
}
