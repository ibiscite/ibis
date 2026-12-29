//! Who still needs what would go from a `.bib`: the rest of the file, and each
//! document of the project that Ibis knows, read now. What nobody can tell
//! counts as needed.
use super::{Document, Why};
use crate::write::{self, Proposals};
use ibis_core::contract::{MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript;
use ibis_sources::bibtex_edit::{BibFile, Name, Need};
use ibis_sources::document;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Documents read for one answer, and how long that may take.
const MAX_DOCUMENTS: usize = 2_000;
const LIMIT: Duration = Duration::from_secs(10);

/// What the project's documents say of the keys asked for, in small letters.
pub(super) struct Cited {
    said: BTreeMap<String, Why>,
    /// Some document that couldn't be read whole.
    unread: Option<String>,
}

enum Kind {
    Text(TextKind),
    Office,
    /// Read only for its words: LyX, Sweave, Org, a notebook and what else can cite.
    Other,
}

/// Files whose words never say who cites: lists, what LaTeX makes from the
/// texts, an editor's older copy, pictures and packed files.
const NO_TEXT: [&str; 26] = [
    "bib", "aux", "bbl", "bcf", "blg", "log", "toc", "lof", "lot", "bak", "pdf", "ps", "eps", "png", "jpg", "jpeg",
    "gif", "tif", "tiff", "webp", "heic", "zip", "gz", "mp3", "mp4", "mov",
];

impl Kind {
    fn of(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        // Word's note that a document is open, and what a Mac adds on foreign drives.
        if name.starts_with("~$") || name.starts_with("._") && added_by_a_mac(path) {
            return None;
        }
        let office = || document::Kind::of(path).map(|_| Self::Office);
        let other = || {
            let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase());
            let text = !kind.is_some_and(|kind| NO_TEXT.contains(&&*kind));
            // Ibis's own copies of a list, and an editor's.
            let copy = name.contains(".ibis-") || name.ends_with('~');
            (text && !copy).then_some(Self::Other)
        };
        TextKind::of(path).map(Self::Text).or_else(office).or_else(other)
    }

    /// The same of a file found in the folder.
    fn found(path: &Path) -> bool {
        match Self::of(path) {
            Some(Self::Other) => !path.is_dir(),
            kind => kind.is_some(),
        }
    }
}

/// Whether it holds what a Mac knows of another file, by its first bytes.
fn added_by_a_mac(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 4];
    std::fs::File::open(path).is_ok_and(|mut file| file.read_exact(&mut start).is_ok()) && start == [0, 5, 0x16, 7]
}

impl Cited {
    /// By the documents of the `.bib` at `path`: those that an earlier change
    /// names, those in its folder, and what they include.
    pub fn around(files: &Proposals, path: &Path, keys: impl IntoIterator<Item = String>, skip: &[&Path]) -> Self {
        let keys: BTreeSet<String> = keys.into_iter().map(|key| key.to_lowercase()).collect();
        let mut cited = Self {
            said: BTreeMap::new(),
            unread: None,
        };
        if keys.is_empty() {
            return cited;
        }
        let mut seen = BTreeSet::new();
        // The include of a LaTeX file is found from the folder of the first one.
        let mut pending: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut add = |path: PathBuf| {
            let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
            pending.push((path, folder));
        };
        let noted = files.logbook().documents_with(&Document::Bib { path: path.into() });
        let cites = |path: &PathBuf| path.extension().is_none_or(|kind| !kind.eq_ignore_ascii_case("bib"));
        // One that isn't there can be on a drive that is away.
        noted.into_iter().filter(cites).for_each(&mut add);
        match path.parent().map(std::fs::read_dir) {
            Some(Ok(entries)) => {
                let paths = entries.flatten().map(|entry| entry.path());
                let paths: BTreeSet<_> = paths.filter(|path| Kind::found(path)).collect();
                for path in &paths {
                    // A second name for a sibling that we already check.
                    if path.is_symlink()
                        && path
                            .canonicalize()
                            .is_ok_and(|real| paths.contains(&real) && path.extension() == real.extension())
                    {
                        continue;
                    }
                    add(path.clone());
                }
            }
            _ => cited.unread = Some(write::place(path.parent().unwrap_or(path))),
        }
        let until = Instant::now() + LIMIT;
        let stop = move || Instant::now() > until;
        while let Some((path, root)) = pending.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            let place = write::place(&path);
            if seen.len() > MAX_DOCUMENTS || stop() {
                cited.unread = Some(place);
                break;
            }
            let read = match Kind::of(&path) {
                Some(Kind::Text(kind)) => text(kind, &path, &root, &mut pending, &stop),
                Some(Kind::Office) => office(&path, &stop),
                Some(Kind::Other) if skip.contains(&path.as_path()) => continue,
                Some(Kind::Other) => other(&path, &stop),
                None => None,
            };
            let Some((cites, rest, whole)) = read else {
                cited.unread = Some(place);
                continue;
            };
            if !whole {
                cited.unread = Some(place.clone());
            }
            if skip.contains(&path.as_path()) {
                continue;
            }
            for key in &keys {
                if cites.contains(key) {
                    cited.said.insert(key.clone(), Why::Used(place.clone()));
                } else if stands(&rest, key) {
                    let why = || Why::CantTell(Some(place.clone()));
                    cited.said.entry(key.clone()).or_insert_with(why);
                }
            }
        }
        cited
    }

    pub(super) fn need(&self, key: &str) -> Option<Why> {
        let said = self.said.get(&key.to_lowercase()).cloned();
        said.or_else(|| self.unread.clone().map(|place| Why::CantTell(Some(place))))
    }
}

/// The keys a document cites as Ibis reads it, all its words outside comments,
/// both in small letters, and whether it was read whole.
type Said = (HashSet<String>, String, bool);

fn text(
    kind: TextKind,
    path: &Path,
    root: &Path,
    pending: &mut Vec<(PathBuf, PathBuf)>,
    stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static),
) -> Option<Said> {
    let bytes = document::read(path, MAX_TEXT_BYTES as u64, Arc::new(stop.clone())).ok()?;
    let text = words(&bytes);
    let text = document::without_bom(&text);
    let scan = manuscript::scan(kind, text, stop);
    let whole = scan.complete() && scan.problems.is_empty() && !scan.unresolved_includes;
    for name in scan.unread_files {
        let folder = match kind {
            TextKind::Typst if name.starts_with('/') => root,
            TextKind::Typst => path.parent().unwrap_or(root),
            _ => root,
        };
        let name = match kind {
            TextKind::Typst => name.trim_start_matches('/'),
            _ => &name,
        };
        let mut include = folder.join(name);
        if kind == TextKind::Latex && include.extension().is_none() {
            include.set_extension("tex");
        }
        pending.push((include, root.into()));
    }
    let cites = scan.citations.into_iter().flat_map(|cited| cited.cites);
    let keys = cites.map(|cite| cite.key.to_lowercase()).collect();
    Some((keys, manuscript::uncommented(kind, text, stop)?.to_lowercase(), whole))
}

fn words(bytes: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<_> = bytes.as_chunks::<2>().0.iter().map(|pair| unit(*pair)).collect();
        String::from_utf16_lossy(&units)
    };
    // A key is plain text in every other old encoding.
    match bytes.get(..2) {
        Some([0xff, 0xfe]) => utf16(u16::from_le_bytes),
        Some([0xfe, 0xff]) => utf16(u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// A text of a kind Ibis can't scan: a key in it can be a citation or not.
fn other(path: &Path, stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static)) -> Option<Said> {
    let bytes = document::read(path, MAX_TEXT_BYTES as u64, Arc::new(stop.clone())).ok()?;
    let marked = matches!(bytes.get(..2), Some([0xff, 0xfe] | [0xfe, 0xff]));
    // Pictures, data and programs hold a zero early on, a text never does.
    let text = marked || !bytes.iter().take(8_000).any(|byte| *byte == 0);
    let said = if text {
        words(&bytes).to_lowercase()
    } else {
        String::new()
    };
    Some((HashSet::new(), said, true))
}

fn office(path: &Path, stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static)) -> Option<Said> {
    let reader = crate::service::document_reader()?;
    let bytes = document::read(path, document::MAX_OFFICE_BYTES, Arc::new(stop.clone())).ok()?;
    let scan = reader.scan_office(&bytes, stop).ok()?;
    let text = reader.office_text(&bytes, stop).ok()?;
    let cites = scan.citations.iter().chain(&scan.aside.citations);
    let keys = cites.flat_map(|cited| cited.cites.iter().map(|cite| cite.key.to_lowercase()));
    let words = text.paragraphs.into_iter().map(|paragraph| paragraph.text);
    let words: Vec<_> = words.chain(text.aside).collect();
    // Markers in a header or a deletion are named there, as places.
    let whole = scan.left.is_empty() && scan.problems.is_empty() && scan.aside.problems.is_empty();
    Some((keys.collect(), words.join("\n").to_lowercase(), whole))
}

/// Whether `key` stands in `text` as a word of its own.
fn stands(text: &str, key: &str) -> bool {
    let letter = |c: char| c.is_alphanumeric() || c == '_';
    // `cedar-east` is another key.
    let goes_on = |mut chars: std::iter::Rev<std::str::Chars<'_>>| match chars.next() {
        Some('-') => chars.next().is_some_and(letter),
        next => next.is_some_and(letter),
    };
    !key.is_empty()
        && text.match_indices(key).any(|(at, _)| {
            let mut after = text[at + key.len()..].chars();
            let on = match after.next() {
                Some('-') => after.next().is_some_and(letter),
                next => next.is_some_and(letter),
            };
            !on && !goes_on(text[..at].chars().rev())
        })
}

/// Why `names` can't go from the list, of which `rest` would stay.
pub(super) fn why(names: &[Name], rest: &BibFile<'_>, cited: &Cited) -> Option<Why> {
    let need = |name: &Name| {
        let document = match name {
            Name::Key(key) => cited.need(key),
            Name::Macro(_) | Name::None => None,
        };
        let list = rest.needs(name).map(|need| match need {
            Need::By(by) => Why::Used(by),
            Need::CantTell => Why::CantTell(None),
        });
        [list, document]
    };
    // Who it is says more than that nobody can tell, and where more than nothing.
    let needs = names.iter().flat_map(need).flatten();
    needs.min_by_key(|why| match why {
        Why::Used(_) => 0,
        Why::CantTell(Some(_)) => 1,
        _ => 2,
    })
}
