//! The entries a document cites, as a file of their own.

use super::super::project::LINKS;
use super::super::resolve::Resolver;
use super::super::{Budget, edit::EditProblem, lexer::RawEntry};
use super::merge::{Definition, Parsed, parse};
use super::{BibFile, Part, order_with_parents, parents, split_blocks};
use std::collections::{BTreeSet, HashMap};

/// How often `@string` blocks may be written again before the file counts as damaged.
const MAX_AGAIN: usize = 100_000;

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

    /// The definition `name` had after the first `epoch` ones.
    fn meant(&self, name: &str, epoch: usize) -> Option<usize> {
        let ids = self.versions.get(name)?;
        ids[..ids.partition_point(|&id| id < epoch)].last().copied()
    }

    /// Give `names` the meanings they had after the first `epoch` definitions. Unless
    /// they all have them now, every definition they rest on is written again in the
    /// order of the file, so putting one right never undoes another.
    fn restore(&mut self, names: &[&str], epoch: usize, out: &mut Vec<&'f str>) -> Option<()> {
        let mut waiting: Vec<_> = names.iter().filter_map(|name| self.meant(name, epoch)).collect();
        if waiting
            .iter()
            .all(|&id| self.now.get(self.definitions[id].name.as_str()) == Some(&id))
        {
            return Some(());
        }
        let mut needed = BTreeSet::new();
        while let Some(id) = waiting.pop() {
            if needed.insert(id) {
                self.left = self.left.checked_sub(1)?;
                waiting.extend(self.definitions[id].uses.iter().filter_map(|used| self.meant(used, id)));
            }
        }
        for id in needed {
            out.push(self.definitions[id].text);
            self.now.insert(&self.definitions[id].name, id);
        }
        Some(())
    }
}

/// How the reader understands these entries: each with everything it inherits and every
/// name spelled out, then the keys it names.
fn understood(
    resolver: &Resolver<'_, '_>,
    entries: &[RawEntry<'_>],
    order: impl Iterator<Item = usize>,
) -> Vec<(String, Vec<String>)> {
    order
        .map(|index| {
            let named = resolver.linked(index, &LINKS).into_iter();
            (
                resolver.resolve(index).source,
                named.map(|at| entries[at].key.clone()).collect(),
            )
        })
        .collect()
}

/// A file of only the entries `keys` names, with the `@string` and
/// `@preamble` blocks they may use and the entries they name themselves, sorted
/// by key so the same keys always give the same bytes. Where one `@string` name
/// has several meanings, the entry's own is written again before it. The result is read
/// again, and refused where the reader would understand any entry differently. Returns
/// the text and the keys that no entry has, or that fit two.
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
    let order = order_with_parents(&parents, chosen.iter().map(|&index| (index, &entries[index])));
    for &index in &order {
        let names: Vec<_> = raw[index]
            .fields
            .iter()
            .flat_map(|field| &field.parts)
            .filter_map(Part::name)
            .collect();
        strings
            .restore(&names, raw[index].macro_epoch, &mut blocks)
            .ok_or(EditProblem::Damaged)?;
        blocks.push(entries[index].text());
    }
    let mut text = blocks.join("\n\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let before = understood(&resolver, &raw, order.iter().copied());
    let Parsed {
        entries: again, macros, ..
    } = parse(&text).map_err(|_| EditProblem::Damaged)?;
    let limit = Budget::for_input(text.len());
    let after = understood(&Resolver::new(macros, &again, &limit), &again, 0..again.len());
    if budget.exhausted() || limit.exhausted() {
        return Err(EditProblem::Damaged);
    }
    if before != after {
        return Err(EditProblem::Altered);
    }
    Ok((text, missing))
}
