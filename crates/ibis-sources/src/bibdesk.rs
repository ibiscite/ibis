//! BibDesk's `bdsk-file-N` fields: a base64 binary property list that keeps
//! the file's path from the `.bib` file's folder as `relativePath`, written
//! plainly or inside a keyed archive. Only that path is read.

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};

/// Encoded bytes read from one field at most.
const MAX_FIELD: usize = 64 * 1024;
/// Objects one property list may hold.
const MAX_OBJECTS: usize = 4096;
/// `bdsk-file-N` fields read from one entry.
pub(crate) const MAX_FILES: usize = 64;

/// The file a `bdsk-file-N` value names, as a path from the library's folder.
pub(crate) fn relative_path(value: &str) -> Option<String> {
    if value.len() > MAX_FIELD {
        return None;
    }
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let list = Plist::read(base64(&compact)?)?;
    let path = list.relative_path()?;
    (!path.is_empty() && !path.starts_with('/') && !path.chars().any(char::is_control)).then_some(path)
}

#[derive(Debug, Clone, PartialEq)]
enum Object {
    Text(String),
    Uid(usize),
    Array(Vec<usize>),
    Dict(Vec<(usize, usize)>),
    Other,
}

struct Plist {
    objects: Vec<Object>,
    top: usize,
}

impl Plist {
    fn read(bytes: Vec<u8>) -> Option<Self> {
        if !bytes.starts_with(b"bplist00") || bytes.len() < 8 + 32 {
            return None;
        }
        let trailer = &bytes[bytes.len() - 32..];
        let offset_size = usize::from(trailer[6]);
        let ref_size = usize::from(trailer[7]);
        let count = usize::try_from(be(&trailer[8..16])?).ok()?;
        let top = usize::try_from(be(&trailer[16..24])?).ok()?;
        let table = usize::try_from(be(&trailer[24..32])?).ok()?;
        if count == 0 || count > MAX_OBJECTS || top >= count || !(1..=8).contains(&offset_size) {
            return None;
        }
        let mut objects = Vec::with_capacity(count);
        for index in 0..count {
            let at = table.checked_add(index.checked_mul(offset_size)?)?;
            let offset = usize::try_from(be(bytes.get(at..at.checked_add(offset_size)?)?)?).ok()?;
            objects.push(object(&bytes, offset, ref_size).unwrap_or(Object::Other));
        }
        Some(Self { objects, top })
    }

    fn text(&self, index: usize) -> Option<&str> {
        match self.objects.get(index)? {
            Object::Text(text) => Some(text),
            _ => None,
        }
    }

    fn value(&self, dict: &[(usize, usize)], key: &str) -> Option<usize> {
        dict.iter()
            .find(|(name, _)| self.text(*name) == Some(key))
            .map(|(_, value)| *value)
    }

    /// `relativePath` in any dictionary, followed through the keyed
    /// archive's `$objects` when it is a reference.
    fn relative_path(&self) -> Option<String> {
        let archived = match self.objects.get(self.top)? {
            Object::Dict(top) => match self.value(top, "$objects").and_then(|index| self.objects.get(index)) {
                Some(Object::Array(items)) => Some(items),
                _ => None,
            },
            _ => None,
        };
        self.objects.iter().find_map(|object| {
            let Object::Dict(dict) = object else { return None };
            let value = self.value(dict, "relativePath")?;
            match self.objects.get(value)? {
                Object::Text(path) => Some(path.clone()),
                Object::Uid(uid) => self.text(*archived?.get(*uid)?).map(str::to_owned),
                _ => None,
            }
        })
    }
}

fn be(bytes: &[u8]) -> Option<u64> {
    (bytes.len() <= 8).then(|| bytes.iter().fold(0u64, |value, byte| (value << 8) | u64::from(*byte)))
}

/// The object at `offset`: its marker's high half is the kind, the low half
/// a length, or 15 when a length object follows.
fn object(bytes: &[u8], offset: usize, ref_size: usize) -> Option<Object> {
    let marker = *bytes.get(offset)?;
    let (kind, info) = (marker >> 4, usize::from(marker & 0x0f));
    let mut at = offset + 1;
    let mut length = || -> Option<usize> {
        if info != 0x0f {
            return Some(info);
        }
        let size_marker = *bytes.get(at)?;
        if size_marker >> 4 != 0x1 {
            return None;
        }
        let size = 1usize << (size_marker & 0x0f);
        let value = usize::try_from(be(bytes.get(at + 1..at + 1 + size)?)?).ok()?;
        at += 1 + size;
        Some(value)
    };
    match kind {
        0x5 => {
            let count = length()?;
            let text = bytes.get(at..at.checked_add(count)?)?;
            Some(Object::Text(String::from_utf8(text.to_vec()).ok()?))
        }
        0x6 => {
            let count = length()?;
            let text = bytes.get(at..at.checked_add(count.checked_mul(2)?)?)?;
            let units: Vec<u16> = text
                .chunks(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            Some(Object::Text(String::from_utf16(&units).ok()?))
        }
        0x8 => Some(Object::Uid(usize::try_from(be(bytes.get(at..at + info + 1)?)?).ok()?)),
        0xa => {
            let count = length()?;
            Some(Object::Array(refs(bytes, at, count, ref_size)?))
        }
        0xd => {
            let count = length()?;
            let keys = refs(bytes, at, count, ref_size)?;
            let values = refs(bytes, at + count.checked_mul(ref_size)?, count, ref_size)?;
            Some(Object::Dict(keys.into_iter().zip(values).collect()))
        }
        _ => Some(Object::Other),
    }
}

fn refs(bytes: &[u8], at: usize, count: usize, ref_size: usize) -> Option<Vec<usize>> {
    if count > MAX_OBJECTS || !(1..=8).contains(&ref_size) {
        return None;
    }
    (0..count)
        .map(|index| {
            let start = at.checked_add(index.checked_mul(ref_size)?)?;
            usize::try_from(be(bytes.get(start..start.checked_add(ref_size)?)?)?).ok()
        })
        .collect()
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let decoder = if text.ends_with('=') {
        STANDARD
    } else {
        STANDARD_NO_PAD
    };
    decoder.decode(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A binary property list: `objects` in order, the first one on top.
    fn plist(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = b"bplist00".to_vec();
        let mut offsets = Vec::new();
        for object in objects {
            offsets.push(bytes.len() as u8);
            bytes.extend_from_slice(object);
        }
        let table = bytes.len() as u64;
        bytes.extend_from_slice(&offsets);
        bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 1, 1]);
        bytes.extend_from_slice(&(objects.len() as u64).to_be_bytes());
        bytes.extend_from_slice(&0u64.to_be_bytes());
        bytes.extend_from_slice(&table.to_be_bytes());
        bytes
    }

    fn ascii(text: &str) -> Vec<u8> {
        let mut bytes = vec![0x50 | text.len() as u8];
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }

    fn encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let mut padded = [0u8; 3];
            padded[..chunk.len()].copy_from_slice(chunk);
            let bits = u32::from_be_bytes([0, padded[0], padded[1], padded[2]]);
            for index in 0..=chunk.len() {
                out.push(ALPHABET[(bits >> (18 - 6 * index) & 63) as usize] as char);
            }
        }
        while !out.len().is_multiple_of(4) {
            out.push('=');
        }
        out
    }

    #[test]
    fn folded_fields_require_complete_base64_and_a_bounded_plist() {
        for path in ["a.pdf", "ab.pdf", "abc.pdf"] {
            let bytes = plist(&[vec![0xd1, 1, 2], ascii("relativePath"), ascii(path)]);
            let field = encode(&bytes);
            let bare = field.trim_end_matches('=');
            for valid in [&field, bare] {
                let folded = format!("{}\r\n\t {}", &valid[..5], &valid[5..]);
                assert_eq!(relative_path(&folded).as_deref(), Some(path));
            }
            for bad in [
                format!("{field}="),
                format!("{bare}!"),
                format!("{field}A"),
                format!("{}{field}", " ".repeat(MAX_FIELD)),
            ] {
                assert_eq!(relative_path(&bad), None);
            }
            if field.ends_with("==") {
                assert_eq!(relative_path(&format!("{bare}=")), None);
            }
            let mut corrupt = bytes;
            let trailer = corrupt.len() - 32;
            corrupt[trailer + 8..trailer + 16].copy_from_slice(&4097u64.to_be_bytes());
            assert_eq!(relative_path(&encode(&corrupt)), None);
        }
    }

    #[test]
    fn keyed_archives_stop_at_one_uid_and_ignore_unrelated_objects() {
        // The dictionary is outside the root walk. The array refers to itself,
        // an unsupported object, the UID itself and the same string twice.
        for (uid, expected) in [
            (0, None),
            (1, None),
            (2, None),
            (3, Some("a.pdf")),
            (4, Some("a.pdf")),
            (5, None),
        ] {
            let bytes = plist(&[
                vec![0xd1, 1, 2],
                ascii("$objects"),
                vec![0xa5, 2, 3, 4, 5, 5],
                vec![0x00],
                vec![0x80, uid],
                ascii("a.pdf"),
                vec![0xd1, 7, 4],
                ascii("relativePath"),
            ]);
            assert_eq!(relative_path(&encode(&bytes)).as_deref(), expected);
        }
    }

    #[test]
    fn bibdesk_names_the_file_plainly_or_through_its_keyed_archive() {
        // BibDesk 1.6 and later: {relativePath: "papers/x.pdf"}.
        let plain = plist(&[vec![0xd1, 1, 2], ascii("relativePath"), ascii("papers/x.pdf")]);
        assert_eq!(relative_path(&encode(&plain)).as_deref(), Some("papers/x.pdf"));
        // Earlier BibDesk: an NSKeyedArchiver whose dictionary points into $objects.
        let archived = plist(&[
            vec![0xd1, 1, 2],
            ascii("$objects"),
            vec![0xa3, 3, 4, 6],
            ascii("$null"),
            vec![0xd1, 5, 7],
            ascii("relativePath"),
            ascii("Lee 2026.pdf"),
            vec![0x80, 2],
        ]);
        assert_eq!(relative_path(&encode(&archived)).as_deref(), Some("Lee 2026.pdf"));
        // An absolute path, or anything else, is not taken.
        let absolute = plist(&[vec![0xd1, 1, 2], ascii("relativePath"), ascii("/x.pdf")]);
        assert_eq!(relative_path(&encode(&absolute)), None);
        assert_eq!(relative_path("bm90IGEgcGxpc3Q="), None);
    }

    #[test]
    fn bibdesk_base64_allows_missing_padding_and_rejects_malformed_groups() {
        for (bytes, expected) in [("YQ==", b"a".as_slice()), ("YWI=", b"ab"), ("YWJj", b"abc")] {
            assert_eq!(base64(bytes).as_deref(), Some(expected));
            assert_eq!(base64(bytes.trim_end_matches('=')).as_deref(), Some(expected));
        }
        for malformed in ["Y", "YQ=", "YQ===", "Y=Q=", "YR==", "YQ==YQ=="] {
            assert_eq!(base64(malformed), None, "{malformed}");
        }
        let plain = plist(&[vec![0xd1, 1, 2], ascii("relativePath"), ascii("x.pdf")]);
        let wrapped = encode(&plain).trim_end_matches('=').replace('Y', "Y \n");
        assert_eq!(relative_path(&wrapped).as_deref(), Some("x.pdf"));
        assert_eq!(relative_path(&"A".repeat(MAX_FIELD + 1)), None);
    }
}
