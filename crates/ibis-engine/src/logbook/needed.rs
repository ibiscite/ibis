//! Who still needs what would go from a `.bib`: the rest of the file, and each
//! document of the project that Ibis knows, read now. What nobody can tell
//! counts as needed.
use super::{Document, Why, file};
use crate::write::{self, Proposals};
use ibis_core::contract::{Fingerprint, MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript;
use ibis_sources::bibtex_edit::{BibFile, Name, Need};
use ibis_sources::document;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Documents read for one answer, and how long that may take.
const MAX_DOCUMENTS: usize = 2_000;
const LIMIT: Duration = Duration::from_secs(10);

/// What the project's documents say of the keys asked for, in small letters.
pub(super) struct Cited {
    said: BTreeMap<String, Why>,
    /// Some document that couldn't be read whole.
    unread: Option<String>,
    pub drafts: Option<Drafts>,
}

/// The folder can gain a draft. An include can live outside that folder.
#[derive(Clone, Default)]
pub(super) struct Drafts {
    neighbours: BTreeSet<PathBuf>,
    read: BTreeMap<PathBuf, Draft>,
}

#[derive(Clone)]
struct Draft {
    stamp: (Fingerprint, u64, SystemTime),
    print: Fingerprint,
}

fn stamp(path: &Path) -> Option<(Fingerprint, u64, SystemTime)> {
    let info = path.symlink_metadata().ok()?;
    Some((file::identity(path)?, info.len(), info.modified().ok()?))
}

pub(super) fn listed(entries: impl Iterator<Item = std::io::Result<PathBuf>>) -> std::io::Result<BTreeSet<PathBuf>> {
    entries
        .filter(|entry| entry.as_deref().map_or(true, Kind::found))
        .collect()
}

fn neighbours(folder: &Path) -> std::io::Result<BTreeSet<PathBuf>> {
    let mut paths = listed(std::fs::read_dir(folder)?.map(|entry| entry.map(|e| e.path())))?;
    // A second name for a sibling that we already check.
    let links: Vec<_> = paths
        .iter()
        .filter(|path| {
            path.is_symlink()
                && ibis_sources::real_path(path)
                    .is_ok_and(|real| paths.contains(&real) && path.extension() == real.extension())
        })
        .cloned()
        .collect();
    for link in links {
        paths.remove(&link);
    }
    Ok(paths)
}

impl Drafts {
    pub fn unchanged(&self, path: &Path, staged: Option<&PathBuf>) -> bool {
        let Some(folder) = path.parent() else { return false };
        let until = Instant::now() + LIMIT;
        let stop = move || Instant::now() > until;
        neighbours(folder).is_ok_and(|mut now| {
            if let Some(staged) = staged {
                now.remove(staged);
            }
            now == self.neighbours
        }) && self.read.iter().all(|(path, before)| {
            !stop()
                && stamp(path).as_ref() == Some(&before.stamp)
                && read(path, &stop).is_some_and(|bytes| Fingerprint::of_bytes(&bytes) == before.print)
        })
    }
}

enum Kind {
    Text(TextKind),
    Office,
    /// Read only for its words: LyX, Sweave, Org, a notebook and what else can cite.
    Other,
}

/// Files whose words never say who cites: lists, what LaTeX makes from the
/// texts, an editor's older copy, pictures and packed files.
const NO_TEXT: &[&str] = &[
    "bib",
    "ris",
    "enw",
    "nbib",
    "aux",
    "bbl",
    "bcf",
    "blg",
    "log",
    "toc",
    "lof",
    "lot",
    "bak",
    "pdf",
    "ps",
    "eps",
    "png",
    "jpg",
    "jpeg",
    "gif",
    "tif",
    "tiff",
    "webp",
    "heic",
    "heif",
    "avif",
    "bmp",
    "ico",
    "psd",
    "svg",
    "raw",
    "jxl",
    "zip",
    "gz",
    "mp3",
    "mp4",
    "mov",
    "db",
    "db3",
    "sqlite",
    "sqlite3",
    "mdb",
    "accdb",
    "db-wal",
    "db-shm",
    "db-journal",
    "sqlite-wal",
    "sqlite-shm",
    "sqlite-journal",
    "sqlite3-wal",
    "sqlite3-shm",
    "sqlite3-journal",
];

impl Kind {
    fn of(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        // Desktop metadata, Word's lock file and AppleDouble sidecars.
        if name.eq_ignore_ascii_case(".DS_Store")
            || name.eq_ignore_ascii_case("desktop.ini")
            || name.starts_with("~$")
            || name.starts_with("._") && added_by_a_mac(path)
        {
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
            drafts: None,
        };
        if keys.is_empty() {
            return cited;
        }
        let folder = path.parent().unwrap_or(path);
        let Ok(neighbours) = neighbours(folder) else {
            cited.unread = Some(write::place(folder));
            return cited;
        };
        let mut drafts = Drafts {
            neighbours,
            ..Default::default()
        };
        for path in skip {
            if matches!(Kind::of(path), Some(Kind::Other)) {
                drafts.neighbours.remove(*path);
            }
        }
        // The include of a LaTeX file is found from the folder of the first one.
        let mut pending: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut add = |path: PathBuf| {
            let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
            pending.push((path, folder));
        };
        let noted = files.logbook().documents_with(&Document::Bib { path: path.into() });
        let list = path;
        // One that isn't there can be on a drive that is away.
        noted.into_iter().filter(|path| !bib(path)).for_each(&mut add);
        drafts.neighbours.iter().cloned().for_each(add);
        let until = Instant::now() + LIMIT;
        let stop = move || Instant::now() > until;
        while let Some((path, root)) = pending.pop() {
            if drafts.read.contains_key(&path) {
                continue;
            }
            let place = write::place(&path);
            if drafts.read.len() >= MAX_DOCUMENTS || stop() {
                cited.unread = Some(place);
                break;
            }
            let kind = Kind::of(&path);
            if bib(&path) && (path == list || crate::service::same_file(&path, list))
                || matches!(kind, Some(Kind::Other)) && skip.contains(&path.as_path())
            {
                continue;
            }
            let Some((stamp, bytes)) = stamp(&path).zip(read(&path, &stop)) else {
                cited.unread = Some(place);
                continue;
            };
            let print = Fingerprint::of_bytes(&bytes);
            drafts.read.insert(path.clone(), Draft { stamp, print });
            let mut own = BTreeSet::new();
            let read = match kind {
                None if bib(&path) => links(&bytes, &keys),
                Some(Kind::Text(kind)) => {
                    let earlier = pending.len();
                    let read = text(kind, &bytes, &path, &root, &mut pending, &stop);
                    let whole = read.as_ref().is_some_and(|(.., whole)| *whole);
                    let alone = whole && kind != TextKind::Latex && !in_a_book(&path);
                    own = elsewhere(pending[earlier..].iter().map(|(file, _)| file), list, &keys, alone);
                    read
                }
                Some(Kind::Office) => office(&bytes, &stop),
                Some(Kind::Other) => other(&bytes, plain(&path)),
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
            for key in keys.difference(&own) {
                if cites.contains(key) {
                    cited.said.insert(key.clone(), Why::Used(place.clone()));
                } else if stands(&rest, key) {
                    let why = || Why::CantTell(Some(place.clone()));
                    cited.said.entry(key.clone()).or_insert_with(why);
                }
            }
        }
        cited.drafts = Some(drafts);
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

fn bib(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
}

/// Whether a project beside the text can give it more lists than it names.
fn in_a_book(text: &Path) -> bool {
    const PROJECTS: [&str; 4] = ["_quarto.yml", "_quarto.yaml", "_metadata.yml", "_bookdown.yml"];
    let mut folders = text.ancestors().skip(1);
    folders.any(|folder| PROJECTS.iter().any(|name| folder.join(name).exists()))
}

/// The keys a text finds in the lists it names itself, when `list` is not one
/// of them: what it cites by them is not the entry in `list`. A text that
/// stands `alone` has no other lists, so a key missing there is missing.
fn elsewhere<'a>(
    named: impl Iterator<Item = &'a PathBuf>,
    list: &Path,
    keys: &BTreeSet<String>,
    alone: bool,
) -> BTreeSet<String> {
    let lists: Vec<_> = named.filter(|file| bib(file)).collect();
    if lists
        .iter()
        .any(|file| *file == list || crate::service::same_file(file, list))
    {
        return BTreeSet::new();
    }
    let texts: Vec<_> = lists.iter().filter_map(|file| write::bib::read(file).ok()).collect();
    let files: Vec<_> = texts.iter().filter_map(|text| BibFile::read(text).ok()).collect();
    if alone && !lists.is_empty() && files.len() == lists.len() {
        return keys.clone();
    }
    let found = |key: &&String| files.iter().any(|file| file.defines(key));
    keys.iter().filter(found).cloned().collect()
}

fn links(bytes: &[u8], keys: &BTreeSet<String>) -> Option<Said> {
    let file = BibFile::read(std::str::from_utf8(bytes).ok()?).ok()?;
    let mut used = HashSet::new();
    let mut whole = true;
    // A chapter with its own parent does not need the copy in this list.
    for key in keys.iter().filter(|key| !file.defines(key)) {
        match file.needs(&Name::Key(key.clone())) {
            Some(Need::By(_)) => {
                used.insert(key.clone());
            }
            Some(Need::CantTell) => whole = false,
            None => {}
        }
    }
    Some((used, String::new(), whole))
}

fn text(
    kind: TextKind,
    bytes: &[u8],
    path: &Path,
    root: &Path,
    pending: &mut Vec<(PathBuf, PathBuf)>,
    stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static),
) -> Option<Said> {
    let text = words(bytes)?;
    let text = document::without_bom(&text);
    let scan = manuscript::scan(kind, text, stop);
    let mut whole = scan.complete() && scan.problems.is_empty() && !scan.unresolved_includes;
    let folder = if kind == TextKind::Typst {
        path.parent().unwrap_or(root)
    } else {
        root
    };
    for name in crate::service::document::bibliography_names(kind, text, folder, root) {
        match name {
            Ok(file) if bib(&file) => pending.push((file, root.into())),
            Err(_) => whole = false,
            _ => {}
        }
    }
    for name in scan.unread_files {
        let folder = if kind == TextKind::Typst && name.starts_with('/') {
            root
        } else {
            folder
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

fn words(bytes: &[u8]) -> Option<String> {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let units: Vec<_> = pairs.iter().copied().map(unit).collect();
        if !rest.is_empty() {
            return None;
        }
        String::from_utf16(&units).ok()
    };
    match bytes.get(..2) {
        Some([0xff, 0xfe]) => utf16(u16::from_le_bytes),
        Some([0xfe, 0xff]) => utf16(u16::from_be_bytes),
        _ if bytes.contains(&0) => None,
        _ => Some(String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// Metadata, databases, images and archives also turn up without their
/// usual names. Some contain filenames in UTF-16.
fn binary_format(bytes: &[u8]) -> bool {
    const HEADERS: &[&[u8]] = &[
        b"\0\0\0\x01Bud1",
        b"bplist00",
        b"\x7fELF",
        b"\xfe\xed\xfa\xce",
        b"\xce\xfa\xed\xfe",
        b"\xfe\xed\xfa\xcf",
        b"\xcf\xfa\xed\xfe",
        b"\xca\xfe\xba\xbe", // Universal binaries and Java classes.
        b"\xbe\xba\xfe\xca",
        b"\xca\xfe\xba\xbf",
        b"\xbf\xba\xfe\xca",
        b"OTTO",
        b"ttcf",
        b"wOFF",
        b"wOF2",
        b"\0\x01\0\0",
        b"<stata_dta><header>",
        b"X\n\0\0\0\x02",
        b"X\n\0\0\0\x03",
        b"BZh",
        b"\xfd7zXZ\0",
        b"SQLite format 3\0",
        b"\x89PNG\r\n\x1a\n",
        b"\xff\xd8\xff",
        b"GIF87a",
        b"GIF89a",
        b"II*\0",
        b"MM\0*",
        b"8BPS",
        b"%PDF-",
        b"PK\x03\x04",
        b"\x1f\x8b",
        b"7z\xbc\xaf\x27\x1c",
        b"Rar!\x1a\x07",
    ];
    let pe = || {
        let offset = u32::from_le_bytes(bytes.get(60..64)?.try_into().ok()?) as usize;
        Some(offset >= 64 && bytes.get(offset..)?.starts_with(b"PE\0\0"))
    };
    HEADERS.iter().any(|header| bytes.starts_with(header))
        || bytes.starts_with(b"MZ") && pe() == Some(true)
        || matches!(bytes, [_, 0x0c..=0x0e, 13, 10, 0..=3, 0, 0, 0, ..]) // Python bytecode.
        || bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
        || bytes.get(4..8) == Some(b"ftyp")
        || bytes.starts_with(b"BM") && bytes.get(6..10) == Some(&[0; 4])
}

fn read(path: &Path, stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static)) -> Option<Vec<u8>> {
    use ibis_sources::zotero_local::closed::with_local_file;
    use std::io::Read;

    let limit = match Kind::of(path) {
        Some(Kind::Text(_)) => Some(MAX_TEXT_BYTES as u64),
        Some(Kind::Office) => Some(document::MAX_OFFICE_BYTES),
        None if bib(path) => return write::bib::read(path).ok().map(String::into_bytes),
        None => return None,
        Some(Kind::Other) => None,
    };
    if let Some(limit) = limit {
        return document::read(path, limit, Arc::new(stop.clone())).ok();
    }
    // Programs can be much larger than the biggest draft we can read.
    with_local_file(path, Arc::new(stop.clone()), document::READ_BUDGET, |file| {
        let mut bytes = Vec::new();
        let mut input = file.take(MAX_TEXT_BYTES as u64 + 1);
        input.by_ref().take(65536).read_to_end(&mut bytes).ok()?;
        if binary_format(&bytes) {
            return Some(Vec::new());
        }
        input.read_to_end(&mut bytes).ok()?;
        (bytes.len() <= MAX_TEXT_BYTES).then_some(bytes)
    })
    .ok()??
}

/// Notes, tables and what a program printed, which have no citations of their
/// own. Someone can still write Markdown or LaTeX in one.
fn plain(path: &Path) -> bool {
    let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase());
    kind.is_some_and(|kind| ["txt", "text", "csv", "tsv", "out", "err"].contains(&&*kind))
}

/// A text of a kind Ibis can't scan: a key in it can be a citation or not. In
/// a `plain` one it is none unless something in the text looks like one.
fn other(bytes: &[u8], plain: bool) -> Option<Said> {
    let marked = matches!(bytes.get(..2), Some([0xff, 0xfe] | [0xfe, 0xff]));
    let said = if !marked && bytes.contains(&0) {
        // Alternating zeros alone are common in binary data. A letter
        // beside one more code unit can be part of an unmarked draft.
        if bytes.windows(4).any(|s| {
            matches!(s, [0, a, 0, b] | [a, 0, b, 0]
            if *a != 0 && *b != 0 && (a.is_ascii_alphabetic() || b.is_ascii_alphabetic()))
        }) {
            return None;
        }
        String::new()
    } else {
        words(bytes)?.to_lowercase()
    };
    let said = if plain && !said.contains('@') && !said.contains("cite") {
        String::new()
    } else {
        said
    };
    Some((HashSet::new(), said, true))
}

fn office(bytes: &[u8], stop: &(impl Fn() -> bool + Clone + Send + Sync + 'static)) -> Option<Said> {
    let reader = crate::service::document_reader()?;
    let scan = reader.scan_office(bytes, stop).ok()?;
    let text = reader.office_text(bytes, stop).ok()?;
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
