//! Zotero library identity. Talking to Zotero is a reader's job
//! (`ibis_sources::zotero_local`).

use std::fmt;

/// Which Zotero library items belong to. Identity is the library plus the
/// item key, never a citation key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
#[schemars(rename = "ZoteroLibrary")]
pub enum Library {
    /// The personal library ("My Library").
    User,
    /// A group library, by its numeric group ID.
    Group(#[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))] u64),
}

/// The library and item in Zotero's own address of an item:
/// `http://zotero.org/users/{local/ID or ID}/items/KEY` in a personal
/// library, `http://zotero.org/groups/ID/items/KEY` in a group.
pub fn item_uri(uri: &str) -> Option<(Library, &str)> {
    let path = uri
        .strip_prefix("http://zotero.org/")
        .or_else(|| uri.strip_prefix("https://zotero.org/"))?;
    let (library, key) = path.rsplit_once("/items/")?;
    let library = match library.split_once('/')? {
        ("users", _) => Library::User,
        ("groups", id) => Library::Group(id.parse::<i64>().ok().filter(|id| *id > 0)? as u64),
        _ => return None,
    };
    crate::syntax::scannable::valid_item_key(key).then_some((library, key))
}

/// Whether `key` is one Zotero gave an item. It never gives the key to another.
pub fn is_item_key(key: &str) -> bool {
    crate::syntax::scannable::valid_item_key(key)
}

/// A zotero.org library read online with the person's API key: a person's
/// own, by their zotero.org user ID, or a group's.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
#[schemars(rename = "ZoteroWebLibrary")]
pub enum WebLibrary {
    /// The personal library of the zotero.org user with this ID.
    User(#[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))] u64),
    /// The group library with this ID.
    Group(#[schemars(range(min = 1, max = 9_223_372_036_854_775_807_u64))] u64),
}

impl std::str::FromStr for WebLibrary {
    type Err = &'static str;
    /// `user/475` or `group/42`, as [`WebLibrary`]'s display writes it.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (kind, id) = text.trim().split_once('/').ok_or("expected user/ID or group/ID")?;
        let id = id
            .parse::<u64>()
            .ok()
            .filter(|id| (1..=i64::MAX as u64).contains(id))
            .ok_or("the ID must be a positive number")?;
        match kind {
            "user" => Ok(Self::User(id)),
            "group" => Ok(Self::Group(id)),
            _ => Err("expected user/ID or group/ID"),
        }
    }
}

impl fmt::Display for WebLibrary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::User(id) => write!(f, "user/{id}"),
            Self::Group(id) => write!(f, "group/{id}"),
        }
    }
}

impl fmt::Display for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Library::User => f.write_str("zotero:user"),
            Library::Group(id) => write!(f, "zotero:group:{id}"),
        }
    }
}
