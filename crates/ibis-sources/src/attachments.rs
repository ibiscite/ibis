//! File-field decoding. Locations stay in the source owner, never the snapshot.
use crate::{SourceWarning, WarningCode};
use ibis_core::contract::{Attachment, Availability, ItemRef, LibraryObject};
use std::path::Path;

const MAX_RECORD_TOKENS: usize = 256;
const MAX_LIBRARY_ATTACHMENTS: usize = 100_000;
const MAX_LIBRARY_TOKENS: usize = 200_000;
const MAX_LIBRARY_BYTES: usize = 64 * 1024 * 1024;
const MAX_FIELD_BYTES: usize = 64 * 1024;
const MAX_RECORD_WORK_BYTES: usize = 256 * 1024;
const MAX_TOKEN_BYTES: usize = 16 * 1024;
pub(crate) const MAX_PATH_BYTES: usize = 4096;

#[derive(Default)]
struct AttachmentBudget {
    tokens: usize,
    attachments: usize,
    bytes: usize,
}
impl AttachmentBudget {
    fn charge(&mut self, record_work: &mut usize, bytes: usize) -> bool {
        if bytes > MAX_RECORD_WORK_BYTES.saturating_sub(*record_work)
            || bytes > MAX_LIBRARY_BYTES.saturating_sub(self.bytes)
        {
            return false;
        }
        *record_work += bytes;
        self.bytes += bytes;
        true
    }
}

pub(crate) fn append(
    fields: Vec<(ItemRef, String, Option<usize>)>,
    objects: &mut Vec<LibraryObject>,
    warnings: &mut Vec<SourceWarning>,
) -> Vec<(usize, String)> {
    append_named(fields, objects, warnings, |_, _, _| {})
}

pub(crate) fn append_named(
    fields: Vec<(ItemRef, String, Option<usize>)>,
    objects: &mut Vec<LibraryObject>,
    warnings: &mut Vec<SourceWarning>,
    mut named: impl FnMut(&ItemRef, &str, &str),
) -> Vec<(usize, String)> {
    let budget = &mut AttachmentBudget::default();
    let mut references = Vec::new();
    for (parent, field, line) in fields {
        if field.is_empty() {
            continue;
        }
        if field.len() > MAX_FIELD_BYTES || field.len() > MAX_LIBRARY_BYTES.saturating_sub(budget.bytes) {
            warnings.push(SourceWarning::at(WarningCode::WorkLimit, line));
            continue;
        }
        budget.bytes += field.len();
        let mut record_work = field.len();
        let mut rest = Some(field.as_str());
        let mut index = 0;
        while rest.is_some() {
            if index >= MAX_RECORD_TOKENS
                || budget.tokens >= MAX_LIBRARY_TOKENS
                || budget.attachments >= MAX_LIBRARY_ATTACHMENTS
            {
                if rest.is_some_and(|rest| !rest.is_empty()) {
                    warnings.push(SourceWarning::at(WarningCode::WorkLimit, line));
                }
                break;
            }
            let encoded = match next_encoded(&mut rest, b';') {
                Ok(Some(encoded)) => encoded,
                Ok(None) => break,
                Err(()) => {
                    warnings.push(SourceWarning::at(WarningCode::WorkLimit, line));
                    break;
                }
            };
            let attachment_index = index;
            index += 1;
            budget.tokens += 1;
            if encoded.trim().is_empty() {
                continue;
            }
            let digits = attachment_index
                .checked_ilog10()
                .map_or(1, |digits| digits as usize + 1);
            let id_bytes = parent.key.len().saturating_add("attachment:".len() + 1 + digits);
            // Reserve the ID and parent before identity cloning or formatting.
            let reference_work = id_bytes
                .saturating_add(parent.key.len())
                .saturating_add(parent.library.as_str().len().saturating_mul(2))
                .saturating_add(digits);
            if !budget.charge(&mut record_work, reference_work) {
                warnings.push(SourceWarning::at(WarningCode::WorkLimit, line));
                break;
            }
            let encoded = encoded.replace("\\;", ";");
            let parsed = decode(&encoded);
            if parsed
                .as_ref()
                .is_some_and(|(_, location, _)| location.len() > MAX_PATH_BYTES)
            {
                warnings.push(SourceWarning::at(WarningCode::WorkLimit, line));
                continue;
            }
            // Keep the name as written even on a system that cannot use the
            // path. A foreign drive must never become a local relative path.
            let mut foreign = None;
            let (title, media_type, path, availability) = match parsed {
                Some((title, location, kind)) => match location_kind(&location) {
                    LocationKind::Online => (title, kind, None, Availability::Online),
                    LocationKind::Unsupported => {
                        if windows_drive(&location) && location.as_bytes().get(2).is_some_and(|b| separator(*b)) {
                            foreign = Some(location);
                        }
                        warnings.push(SourceWarning::at(WarningCode::InvalidAttachment, line));
                        (title, kind, None, Availability::Unknown)
                    }
                    LocationKind::File => (title, kind, Some(location), Availability::Unknown),
                },
                None => {
                    warnings.push(SourceWarning::at(WarningCode::InvalidAttachment, line));
                    (String::new(), String::new(), None, Availability::Unknown)
                }
            };
            // Exact reservation avoids geometric growth while appending a long
            // native key followed by its numeric attachment suffix.
            let mut key = String::with_capacity(id_bytes);
            key.push_str("attachment:");
            key.push_str(&parent.key);
            key.push(':');
            key.push_str(&attachment_index.to_string());
            let id = ItemRef {
                library: parent.library.clone(),
                key,
            };
            if let Some(name) = path
                .as_deref()
                .or(foreign.as_deref())
                .and_then(crate::reading::attachment_name)
            {
                named(&parent, &id.key, name);
            }
            if let Some(path) = path {
                references.push((objects.len(), path));
            }
            budget.attachments += 1;
            objects.push(LibraryObject::Attachment(Attachment {
                id,
                parent: Some(parent.clone()),
                title,
                media_type,
                availability,
                content_hash: None,
            }));
        }
    }
    references
}

/// One attachment a `file` field names: the text between its `;`, as
/// written, and the file's location when it is a path relative to the
/// library's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileToken {
    pub written: String,
    /// Where the file is on this computer, in full or from the library's folder.
    pub path: Option<String>,
    pub relative: Option<String>,
}

/// Each attachment a `file` field's value names, in order.
pub fn file_tokens(field: &str) -> Vec<FileToken> {
    read_tokens(field).0
}

/// [`file_tokens`], none when the field holds more than could be read.
pub(crate) fn all_file_tokens(field: &str) -> Option<Vec<FileToken>> {
    let (tokens, whole) = read_tokens(field);
    whole.then_some(tokens)
}

fn read_tokens(field: &str) -> (Vec<FileToken>, bool) {
    let mut rest = Some(field);
    let mut tokens = Vec::new();
    loop {
        let written = match next_encoded(&mut rest, b';') {
            Ok(None) => return (tokens, true),
            Ok(Some(written)) if tokens.len() < MAX_RECORD_TOKENS => written,
            _ => return (tokens, false),
        };
        let path = decode(&written.replace("\\;", ";"))
            .and_then(|(_, location, _)| matches!(location_kind(&location), LocationKind::File).then_some(location));
        let relative = path.clone().filter(|location| {
            !Path::new(location).is_absolute() && !windows_drive(location) && !location.starts_with(['/', '\\'])
        });
        tokens.push(FileToken {
            written: written.to_owned(),
            path,
            relative,
        });
    }
}

/// `path` as a `file` field writes it.
pub fn written_path(path: &str) -> String {
    path.replace(':', "\\:").replace(';', "\\;")
}

/// `token` naming `new` where it named the relative path `old`, when `old`
/// is written there plainly, once.
pub fn relocated(token: &str, old: &str, new: &str) -> Option<String> {
    let (old, new) = (written_path(old), written_path(new));
    (token.matches(old.as_str()).count() == 1).then(|| token.replacen(old.as_str(), &new, 1))
}

enum LocationKind {
    File,
    Online,
    Unsupported,
}
fn separator(byte: u8) -> bool {
    matches!(byte, b'/' | b'\\')
}
pub(crate) fn windows_drive(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
fn windows_namespace(text: &str) -> bool {
    let bytes = text.as_bytes();
    // Windows accepts either slash in a UNC/device prefix, including mixed
    // pairs. Single backslash roots and NT device namespaces are unsupported.
    if bytes.first() == Some(&b'\\') || bytes.len() >= 2 && separator(bytes[0]) && separator(bytes[1]) {
        return true;
    }
    bytes.first().is_some_and(|byte| separator(*byte))
        && text
            .trim_start_matches(['/', '\\'])
            .split(['/', '\\'])
            .next()
            .is_some_and(|part| {
                ["??", "device", "global??", "globalroot"]
                    .iter()
                    .any(|name| part.eq_ignore_ascii_case(name))
            })
}
pub(crate) fn scheme(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once(':')?;
    (name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte)))
    .then_some((name, rest))
}
fn direct_uri(text: &str) -> bool {
    scheme(text).is_some_and(|(name, rest)| {
        rest.starts_with("//")
            || [
                "file", "http", "https", "ftp", "sftp", "smb", "nfs", "ssh", "dav", "davs", "data", "mailto", "urn",
                "about",
            ]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
    })
}
fn location_kind(text: &str) -> LocationKind {
    if windows_namespace(text) {
        return LocationKind::Unsupported;
    }
    if windows_drive(text) {
        return if cfg!(windows) && text.as_bytes().get(2).is_some_and(|byte| separator(*byte)) {
            LocationKind::File
        } else {
            LocationKind::Unsupported
        };
    }
    if let Some((name, rest)) = scheme(text) {
        return if (name.eq_ignore_ascii_case("http") || name.eq_ignore_ascii_case("https")) && rest.starts_with("//") {
            LocationKind::Online
        } else {
            LocationKind::Unsupported
        };
    }
    LocationKind::File
}
/// The path of a `file:` link to this computer (`file:///` or
/// `file://localhost/`), percent-decoded once. A link naming another host
/// is never a local file.
fn file_link_path(text: &str) -> Option<String> {
    let link = url::Url::parse(text).ok()?;
    if link.scheme() != "file" || link.host_str().is_some_and(|host| !host.is_empty()) || link.query().is_some() {
        return None;
    }
    let path = link.to_file_path().ok()?.into_os_string().into_string().ok()?;
    (!windows_namespace(&path) && !path.chars().any(char::is_control)).then_some(path)
}

/// A file field as its library wrote it, in the form [`decode`] reads.
/// Mendeley writes a Windows path's backslash as `$\backslash$`, and on
/// other systems a TeX escape such as `\_` stands for the character itself.
fn unescape(text: &str) -> std::borrow::Cow<'_, str> {
    let mut text = std::borrow::Cow::Borrowed(text);
    if text.contains("$\\backslash$") {
        text = text
            .replace("$\\backslash$:", "\\:")
            .replace("$\\backslash$", "\\")
            .into();
    }
    if !cfg!(windows)
        && !windows_drive(&text)
        && ["\\_", "\\&", "\\%", "\\#", "\\$"]
            .iter()
            .any(|escape| text.contains(escape))
    {
        text = text
            .replace("\\_", "_")
            .replace("\\&", "&")
            .replace("\\%", "%")
            .replace("\\#", "#")
            .replace("\\$", "$")
            .into();
    }
    text
}

fn decode(text: &str) -> Option<(String, String, String)> {
    let text = unescape(text.trim());
    let text = text.as_ref();
    if text.len() > MAX_TOKEN_BYTES || text.chars().any(char::is_control) {
        return None;
    }
    // In a Mendeley path:type pair the drive or file URI can contain
    // another colon. Keep HTTP URLs intact, including their ports.
    if let Some((path, kind)) = text.rsplit_once(':')
        && is_media_type(kind)
    {
        if windows_drive(path) && !path[2..].contains(':') {
            return Some((String::new(), path.trim().into(), normalize_media(kind)));
        }
        if let Some(location) = file_link_path(path) {
            return Some((String::new(), location, normalize_media(kind)));
        }
    }
    // Recognise URI syntax before colons can be mistaken for MIME separators.
    if direct_uri(text) {
        if let Some(path) = file_link_path(text) {
            let kind = mime(&path);
            return Some((String::new(), path, kind));
        }
        return matches!(location_kind(text), LocationKind::Online)
            .then(|| (String::new(), text.into(), String::new()));
    }
    if windows_drive(text) {
        return (!text[2..].contains(':')).then(|| (String::new(), text.into(), mime(text)));
    }
    let fields = split_escaped(text, ':')?;
    let (title, location, kind) = match fields.as_slice() {
        [path] => (String::new(), path.trim().to_owned(), None),
        // Mendeley Desktop on macOS and Linux drops an absolute path's first slash.
        [title, path, kind] if title.is_empty() && is_media_type(kind) && mendeley_absolute(path) => {
            (String::new(), format!("/{}", path.trim()), Some(kind))
        }
        [title, path, kind] if is_media_type(kind) => (title.trim().to_owned(), path.trim().to_owned(), Some(kind)),
        // For JabRef labels, infer the media type from the path. A scheme-like
        // title needs a path with a separator or extension to disambiguate it.
        [title, path, _]
            if scheme(text).is_none() || path.contains(['/', '\\']) || Path::new(path.trim()).extension().is_some() =>
        {
            (title.trim().to_owned(), path.trim().to_owned(), None)
        }
        [path, kind] if is_media_type(kind) => (String::new(), path.trim().to_owned(), Some(kind)),
        _ => return None,
    };
    // JabRef and BibDesk may keep a `file:` link inside the field.
    let location = if direct_uri(&location) {
        file_link_path(&location)?
    } else {
        location
    };
    if location.is_empty() {
        None
    } else {
        let media_type = kind.map_or_else(|| mime(&location), |kind| normalize_media(kind));
        Some((title, location, media_type))
    }
}
/// A path Mendeley wrote from the root without its slash: `Users/…` on
/// macOS, `home/…` on Linux, or a mounted volume.
fn mendeley_absolute(path: &str) -> bool {
    !cfg!(windows)
        && ["Users/", "home/", "Volumes/", "media/", "mnt/"]
            .iter()
            .any(|root| path.trim_start().starts_with(root))
}

fn is_media_type(text: &str) -> bool {
    let text = text.trim();
    if ["pdf", "html", "epub", "txt"]
        .iter()
        .any(|kind| text.eq_ignore_ascii_case(kind))
    {
        return true;
    }
    ibis_core::model::is_media_type(text)
}
fn normalize_media(text: &str) -> String {
    match text.trim().to_ascii_lowercase().as_str() {
        "pdf" => "application/pdf".into(),
        "html" => "text/html".into(),
        "epub" => "application/epub+zip".into(),
        "txt" => "text/plain".into(),
        other => other.into(),
    }
}
fn mime(path: &str) -> String {
    match Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("pdf") => "application/pdf",
        Some("html" | "htm") => "text/html",
        Some("epub") => "application/epub+zip",
        Some("xhtml") => "application/xhtml+xml",
        Some("txt") => "text/plain",
        Some("md" | "markdown") => "text/markdown",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        _ => "application/octet-stream",
    }
    .into()
}
// Scan lazily with a byte bound; never allocate all semicolon-separated tokens.
// ASCII delimiter positions are UTF-8 boundaries, even though this scans bytes.
fn next_encoded<'a>(rest: &mut Option<&'a str>, delimiter: u8) -> Result<Option<&'a str>, ()> {
    let Some(text) = rest.take() else {
        return Ok(None);
    };
    let bytes = text.as_bytes();
    let mut position = 0;
    while position < bytes.len() {
        if position > MAX_TOKEN_BYTES {
            return Err(());
        }
        if bytes[position] == b'\\' && bytes.get(position + 1) == Some(&delimiter) {
            position += 2;
        } else if bytes[position] == delimiter {
            *rest = Some(&text[position + 1..]);
            return Ok(Some(&text[..position]));
        } else {
            position += 1;
        }
    }
    if text.len() > MAX_TOKEN_BYTES {
        return Err(());
    }
    Ok(Some(text))
}
// Only delimiter escapes are decoded; ordinary Windows backslashes stay literal.
fn split_escaped(text: &str, delimiter: char) -> Option<Vec<String>> {
    let mut rest = Some(text);
    let mut values = Vec::with_capacity(3);
    while let Some(value) = next_encoded(&mut rest, delimiter as u8).ok()? {
        if values.len() == 3 {
            return None;
        }
        values.push(value.replace(
            if delimiter == ':' { "\\:" } else { "\\;" },
            if delimiter == ':' { ":" } else { ";" },
        ));
    }
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::LibraryId;
    #[test]
    fn literal_paths_and_jabref_fields_keep_spaces_and_escaped_delimiters() {
        assert_eq!(
            decode("one  two.pdf"),
            Some((String::new(), "one  two.pdf".into(), "application/pdf".into()))
        );
        assert_eq!(
            decode(r"Label:C\:\\synthetic.pdf:PDF"),
            Some(("Label".into(), r"C:\\synthetic.pdf".into(), "application/pdf".into()))
        );
        assert!(decode("ambiguous:thing:else").is_none());
        assert_eq!(
            split_escaped(r"one\;two.pdf;three.pdf", ';'),
            Some(vec!["one;two.pdf".into(), "three.pdf".into()])
        );
    }

    #[test]
    fn jabref_attachments_infer_media_type_for_unknown_and_empty_labels() {
        let docx = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
        for (field, title, path, media_type) in [
            (":coast.docx:Word 2007+", "", "coast.docx", docx),
            (":coast.docx:Word", "", "coast.docx", docx),
            (":coast.docx:", "", "coast.docx", docx),
            (
                "Coast:coast.odt:OpenDocument text",
                "Coast",
                "coast.odt",
                "application/vnd.oasis.opendocument.text",
            ),
            (r":C\:/x/coast.docx:Word 2007+", "", "C:/x/coast.docx", docx),
            (":coast.data:Custom", "", "coast.data", "application/octet-stream"),
        ] {
            assert_eq!(
                decode(field),
                Some((title.into(), path.into(), media_type.into())),
                "{field}"
            );
        }
    }

    fn check(text: &str) -> (Vec<LibraryObject>, usize, Vec<SourceWarning>) {
        let parent = ItemRef {
            library: LibraryId::digest(b"invented"),
            key: "record:one".into(),
        };
        let mut objects = Vec::new();
        let mut warnings = Vec::new();
        let paths = append(vec![(parent, text.into(), Some(2))], &mut objects, &mut warnings);
        (objects, paths.len(), warnings)
    }

    #[test]
    fn remote_windows_prefixes_are_not_local_references() {
        for location in [
            r"\/attacker.example/share/x.pdf",
            r"/\host\share\x.pdf",
            r"\\host\share\x.pdf",
            "//host/share/x.pdf",
            r"\\?\UNC\host\share\x.pdf",
            r"\\?\C:\invented.pdf",
            r"\\.\pipe\invented",
            r"/\?\UNC\host\share\x.pdf",
            r"\??\UNC\host\share\x.pdf",
            "/??/UNC/host/share/x.pdf",
            "file://host/share/x.pdf",
            "file:///invented/query.pdf?x=1",
            r"file:\\host\share\x.pdf",
            "C:invented.pdf",
        ] {
            let (_, references, warnings) = check(location);
            assert_eq!(references, 0, "unsupported location must not be probed: {location}");
            assert!(
                warnings
                    .iter()
                    .any(|warning| warning.code == WarningCode::InvalidAttachment)
            );
        }
    }

    #[test]
    fn file_links_mendeley_backslashes_and_tex_escapes_name_the_file() {
        let pdf = |path: &str| Some((String::new(), path.to_owned(), "application/pdf".to_owned()));
        assert_eq!(decode(r"C:\papers\invented.pdf:pdf"), pdf(r"C:\papers\invented.pdf"));
        assert_eq!(decode("D:/papers/a.pdf:application/pdf"), pdf("D:/papers/a.pdf"));
        assert!(decode("D:/papers/a.pdf:stream:pdf").is_none());
        #[cfg(not(windows))]
        {
            assert_eq!(decode("file:///invented/a%20b.pdf:pdf"), pdf("/invented/a b.pdf"));
            assert_eq!(decode("FILE:///invented/a%20b.pdf"), pdf("/invented/a b.pdf"));
            assert_eq!(
                decode("file://localhost/invented/c%2520.pdf"),
                pdf("/invented/c%20.pdf")
            );
            assert_eq!(
                decode(":file\\:///invented/d.pdf:PDF"),
                Some((String::new(), "/invented/d.pdf".into(), "application/pdf".into()))
            );
            assert_eq!(
                decode("papers/one\\_two \\& three.pdf"),
                pdf("papers/one_two & three.pdf")
            );
            // A plain path keeps a literal percent sign.
            assert_eq!(decode("papers/50%25.pdf"), pdf("papers/50%25.pdf"));
            // Mendeley on macOS writes an absolute path without its first slash.
            assert_eq!(
                decode(":Users/invented/Documents/Mendeley Desktop/x.pdf:pdf"),
                pdf("/Users/invented/Documents/Mendeley Desktop/x.pdf")
            );
            assert_eq!(decode(":papers/x.pdf:PDF"), pdf("papers/x.pdf"));
        }
        assert_eq!(
            decode(":C$\\backslash$:/Users/invented/x.pdf:pdf"),
            Some((
                String::new(),
                "C:/Users/invented/x.pdf".into(),
                "application/pdf".into()
            ))
        );
    }

    #[test]
    fn attachment_expansion_is_bounded_before_metadata() {
        let (objects, references, warnings) = check(&"x;".repeat(20_000));
        assert!(objects.len() <= 256);
        assert!(references <= 256);
        assert!(warnings.iter().any(|warning| warning.code == WarningCode::WorkLimit));
    }
}
