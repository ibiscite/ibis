//! The entries a document cites, as a file of their own.

use super::super::project::LINKS;
use super::super::resolve::Resolver;
use super::super::{Budget, edit::EditProblem};
use super::merge::{Definition, Parsed, parse};
use super::{BibFile, Part, order_with_parents, parents, split_blocks};
use std::collections::{BTreeSet, HashMap};

/// How often `@string` blocks may be written again before the file counts as damaged.
const MAX_AGAIN: usize = 100_000;
/// How deep abbreviations may stand in one another, as the reader allows.
const MAX_DEPTH: usize = 64;

/// The `@string` definitions of a file, and the one each name has where the new
/// file ends so far.
struct Strings<'f> {
    definitions: &'f [Definition<'f>],
    versions: HashMap<&'f str, Vec<usize>>,
    now: HashMap<&'f str, usize>,
    left: usize,
}

impl<'f> Strings<'f> {
    fn new(definitions: &'f [Definition<'f>]) -> Self {
        let mut versions: HashMap<&str, Vec<usize>> = HashMap::new();
        for (id, definition) in definitions.iter().enumerate() {
            versions.entry(&definition.name).or_default().push(id);
        }
        let now = versions
            .iter()
            .filter_map(|(name, ids)| Some((*name, *ids.last()?)))
            .collect();
        Self {
            definitions,
            versions,
            now,
            left: MAX_AGAIN,
        }
    }

    /// Write again what `name` meant after the first `epoch` definitions, unless it
    /// means that now. A name defined only later takes that one meaning.
    fn restore(&mut self, name: &str, epoch: usize, depth: usize, out: &mut Vec<&'f str>) -> Option<()> {
        let Some(ids) = self.versions.get(name) else {
            return Some(());
        };
        let Some(&id) = ids[..ids.partition_point(|&id| id < epoch)].last() else {
            return Some(());
        };
        let definition = &self.definitions[id];
        if self.now.get(name) == Some(&id) {
            return Some(());
        }
        self.left = self.left.checked_sub(1)?;
        for used in &definition.uses {
            self.restore(used, id, depth.checked_sub(1)?, out)?;
        }
        out.push(definition.text);
        self.now.insert(&definition.name, id);
        Some(())
    }
}

/// A file of only the entries `keys` names, with the `@string` and
/// `@preamble` blocks they may use and the entries they name themselves, sorted
/// by key so the same keys always give the same bytes. Where one `@string` name
/// has several meanings, the entry's own is written again before it. Returns the
/// text and the keys that no entry has, or that fit two.
pub fn extract(file: &BibFile<'_>, keys: &[String]) -> Result<(String, Vec<String>), EditProblem> {
    let Parsed {
        entries: raw,
        macros,
        definitions,
    } = parse(file.text()).map_err(|_| EditProblem::Damaged)?;
    let entries = file.entries();
    if raw.len() != entries.len() {
        return Err(EditProblem::Damaged);
    }
    let budget = Budget::for_input(file.text().len());
    let resolver = Resolver::new(macros, &raw, &budget);
    let mut missing = Vec::new();
    let mut wanted = Vec::new();
    for key in keys {
        match resolver.find(key) {
            Some(index) => wanted.push(index),
            None => missing.push(key.clone()),
        }
    }
    let mut chosen = BTreeSet::new();
    let mut parents = parents(file);
    while let Some(index) = wanted.pop() {
        if !chosen.insert(index) {
            continue;
        }
        wanted.extend(resolver.linked(index, &LINKS));
        let inherits = resolver.linked(index, &["crossref", "xdata"]);
        parents.extend(inherits.into_iter().map(|parent| raw[parent].key.to_lowercase()));
    }
    if budget.exhausted() {
        return Err(EditProblem::Damaged);
    }
    let mut blocks: Vec<&str> = split_blocks(file.text())
        .0
        .into_iter()
        .filter(|block| matches!(block.kind.as_str(), "preamble" | "string"))
        .map(|block| block.text)
        .collect();
    let mut strings = Strings::new(&definitions);
    for index in order_with_parents(&parents, chosen.iter().map(|&index| (index, &entries[index]))) {
        for name in raw[index]
            .fields
            .iter()
            .flat_map(|field| &field.parts)
            .filter_map(Part::name)
        {
            strings
                .restore(name, raw[index].macro_epoch, MAX_DEPTH, &mut blocks)
                .ok_or(EditProblem::Damaged)?;
        }
        blocks.push(entries[index].text());
    }
    let mut text = blocks.join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    Ok((text, missing))
}
