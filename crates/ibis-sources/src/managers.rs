//! Recent libraries and exports from other reference managers, found for setup.
//!
//! JabRef keeps the libraries it had open (`lastEdited`) and its recent
//! libraries (`recentDatabases`) in Java's preference store under
//! `/org/jabref`: an XML file on Linux, a property list on macOS and the
//! registry on Windows. Ibis only reads them, and never changes JabRef.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use quick_xml::Reader;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use quick_xml::events::Event;
use std::path::{Path, PathBuf};

/// The most files one manager may suggest.
const MAX_FOUND: usize = 5;

/// A library suggested by a manager’s preferences or its export location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundFile {
    pub from_preferences: bool,
    pub path: PathBuf,
}

/// JabRef's two path lists, open libraries first.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
const JABREF_KEYS: [&str; 2] = ["lastEdited", "recentDatabases"];

// People choose where to export. Probe common names directly in shared
// folders and only list files inside a manager's own named folder.
#[allow(clippy::disallowed_methods)]
pub fn exports(
    home: &Path,
    mut found: Vec<FoundFile>,
    names: &[&str],
    folders: &[&str],
    extension: &str,
) -> Vec<FoundFile> {
    let documents = home.join("Documents");
    let downloads = home.join("Downloads");
    let mut candidates = Vec::new();
    for root in [documents.as_path(), downloads.as_path(), home] {
        for name in names {
            candidates.push(root.join(name));
            if cfg!(target_os = "linux") {
                candidates.push(root.join(name.to_ascii_lowercase()));
            }
        }
        for folder in folders {
            let dir = root.join(folder);
            if !dir.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            let mut files: Vec<_> = entries
                .take(256)
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
                        && !display_name(path).starts_with('.')
                })
                .collect();
            files.sort();
            candidates.extend(files);
        }
    }
    for path in candidates {
        if found.len() >= MAX_FOUND {
            break;
        }
        if path.symlink_metadata().is_ok_and(|meta| meta.is_file()) && !found.iter().any(|file| file.path == path) {
            found.push(FoundFile {
                from_preferences: false,
                path,
            });
        }
    }
    found
}

#[allow(clippy::disallowed_methods)]
pub fn jabref_files_in(home: &Path) -> Vec<FoundFile> {
    let lists = jabref_lists(home);
    let mut found: Vec<FoundFile> = Vec::new();
    for path in lists.iter().flat_map(|list| java_list(list)).map(PathBuf::from) {
        let wanted = path.is_absolute()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    crate::library_file_extensions().any(|wanted| wanted.eq_ignore_ascii_case(extension))
                });
        if wanted && path.is_file() && !found.iter().any(|seen| seen.path == path) {
            found.push(FoundFile {
                from_preferences: true,
                path,
            });
            if found.len() == MAX_FOUND {
                break;
            }
        }
    }
    found
}

/// The raw values of JabRef's path lists, in [`JABREF_KEYS`] order.
#[allow(clippy::disallowed_methods)]
fn jabref_lists(home: &Path) -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        // The packaged app, then the Flatpak, which keeps its own home.
        [
            home.join(".java/.userPrefs/org/jabref/prefs.xml"),
            home.join(".var/app/org.jabref.jabref/.java/.userPrefs/org/jabref/prefs.xml"),
        ]
        .iter()
        .filter_map(|file| std::fs::read(file).ok())
        .flat_map(|xml| java_xml_values(&xml, &JABREF_KEYS))
        .collect()
    }
    #[cfg(target_os = "macos")]
    {
        let file = home.join("Library/Preferences/com.apple.java.util.prefs.plist");
        // The store is a binary property list; plutil turns it into XML.
        std::process::Command::new("/usr/bin/plutil")
            .args(["-convert", "xml1", "-o", "-"])
            .arg(&file)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| plist_values(&output.stdout, &["/", "org/", "jabref/"], &JABREF_KEYS))
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        // HKCU belongs to the current profile only.
        if std::env::var_os("USERPROFILE").as_deref() != Some(home.as_os_str()) {
            return Vec::new();
        }
        JABREF_KEYS
            .iter()
            .filter_map(|key| {
                use std::os::windows::process::CommandExt as _;
                // No console window: a background engine has none to share,
                // so Windows would open a terminal window for each query.
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                let output = std::process::Command::new("reg.exe")
                    .args(["query", r"HKCU\Software\JavaSoft\Prefs\org\jabref", "/v"])
                    .arg(windows_java_string(key))
                    .stdin(std::process::Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .ok()
                    .filter(|output| output.status.success())?;
                reg_value(&String::from_utf8_lossy(&output.stdout)).map(|value| java_from_windows(&value))
            })
            .collect()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = home;
        Vec::new()
    }
}

/// Java's preference lists: `;` separates, `\` escapes `;` and itself.
fn java_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('\\' | ';')) => item.push(chars.next().unwrap_or('\\')),
            ';' => items.push(std::mem::take(&mut item)),
            _ => item.push(c),
        }
    }
    items.push(item);
    items.retain(|item| !item.trim().is_empty());
    items
}

/// The values of `keys` in Java's XML preference file, in `keys` order.
#[cfg(any(target_os = "linux", test))]
fn java_xml_values(xml: &[u8], keys: &[&str]) -> Vec<String> {
    let mut reader = Reader::from_reader(xml);
    let mut values: Vec<(usize, String)> = Vec::new();
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Empty(entry) | Event::Start(entry)) if entry.name().into_inner().as_bytes() == b"entry" => {
                let attribute = |name: &[u8]| attribute(&entry, name);
                if let (Some(key), Some(value)) = (attribute(b"key"), attribute(b"value"))
                    && let Some(order) = keys.iter().position(|wanted| *wanted == key)
                {
                    values.push((order, value));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
    values.sort_by_key(|(order, _)| *order);
    values.into_iter().map(|(_, value)| value).collect()
}

/// The string values of `keys` in the dictionary at `path` of an XML
/// property list, in `keys` order.
#[cfg(any(target_os = "macos", test))]
fn plist_values(xml: &[u8], path: &[&str], keys: &[&str]) -> Vec<String> {
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    // The keys of the dictionaries entered, and the key read last.
    let mut entered: Vec<Option<String>> = Vec::new();
    let mut key: Option<String> = None;
    // The text of the open <key> or <string>.
    let mut text: Option<String> = None;
    let mut values: Vec<(usize, String)> = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => match element.name().into_inner().as_bytes() {
                b"dict" => entered.push(key.take()),
                b"key" | b"string" => text = Some(String::new()),
                _ => {}
            },
            Ok(Event::Text(chunk)) => {
                if let Some(text) = text.as_mut() {
                    text.push_str(&chunk.xml10_content());
                }
            }
            Ok(Event::GeneralRef(entity)) => {
                if let (Some(text), Ok(c)) = (text.as_mut(), reference(&entity)) {
                    text.push(c);
                }
            }
            Ok(Event::End(element)) => match element.name().into_inner().as_bytes() {
                b"dict" => {
                    entered.pop();
                }
                b"key" => key = text.take(),
                b"string" => {
                    // The root dictionary has no key; the path starts below it.
                    let here: Vec<&str> = entered.iter().skip(1).filter_map(|key| key.as_deref()).collect();
                    if let Some(value) = text.take()
                        && here == path
                        && let Some(order) = key
                            .as_deref()
                            .and_then(|key| keys.iter().position(|wanted| *wanted == key))
                    {
                        values.push((order, value));
                    }
                    key = None;
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }
    values.sort_by_key(|(order, _)| *order);
    values.into_iter().map(|(_, value)| value).collect()
}

/// The value of attribute `name` on an element, unescaped.
#[cfg(any(target_os = "linux", test))]
fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.into_inner().as_bytes() == name)?
        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
        .ok()
        .map(|value| value.into_owned())
}

/// The character an entity reference stands for: XML's own five and
/// character references.
#[cfg(any(target_os = "macos", test))]
fn reference(reference: &quick_xml::events::BytesRef<'_>) -> Result<char, ()> {
    if reference.is_char_ref() {
        return reference.resolve_char_ref().ok().flatten().ok_or(());
    }
    match reference.as_bytes() {
        b"amp" => Ok('&'),
        b"lt" => Ok('<'),
        b"gt" => Ok('>'),
        b"quot" => Ok('"'),
        b"apos" => Ok('\''),
        _ => Err(()),
    }
}

/// Java's registry spelling of a name: `/` before capitals, `//` for `\`,
/// `\` for `/`, and `/u` with four hex digits outside printable ASCII.
#[cfg(any(windows, test))]
fn windows_java_string(value: &str) -> String {
    let mut encoded = String::new();
    for c in value.chars() {
        match c {
            '\\' => encoded.push_str("//"),
            '/' => encoded.push('\\'),
            c if c.is_ascii_uppercase() => {
                encoded.push('/');
                encoded.push(c);
            }
            c if (' '..='\u{7e}').contains(&c) => encoded.push(c),
            c => {
                let mut units = [0; 2];
                for unit in c.encode_utf16(&mut units) {
                    encoded.push_str(&format!("/u{unit:04x}"));
                }
            }
        }
    }
    encoded
}

/// The reverse of [`windows_java_string`].
#[cfg(any(windows, test))]
fn java_from_windows(value: &str) -> String {
    let mut units: Vec<u16> = Vec::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '/' => match chars.next() {
                Some('/') => units.push(u16::from(b'\\')),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Ok(unit) = u16::from_str_radix(&hex, 16) {
                        units.push(unit);
                    }
                }
                Some(next) => units.extend(next.encode_utf16(&mut [0; 2]).iter()),
                None => {}
            },
            '\\' => units.push(u16::from(b'/')),
            c => units.extend(c.encode_utf16(&mut [0; 2]).iter()),
        }
    }
    String::from_utf16_lossy(&units)
}

/// The data of the one value `reg query /v` printed.
#[cfg(any(windows, test))]
fn reg_value(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let (_, data) = line.split_once("REG_SZ")?;
        Some(data.trim_start().to_owned())
    })
}

/// The file name a setup row shows for `path`.
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_counts_recent_libraries_towards_each_managers_limit() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("JabRef");
        std::fs::create_dir(&folder).unwrap();
        for n in 0..=MAX_FOUND {
            std::fs::write(folder.join(format!("{n}.bib")), "").unwrap();
        }
        let recent = folder.join("0.bib");
        let found = vec![FoundFile {
            from_preferences: true,
            path: recent.clone(),
        }];
        let found = exports(home.path(), found, &[], &["JabRef"], "bib");
        assert_eq!(found.len(), MAX_FOUND);
        assert_eq!(found.iter().filter(|file| file.path == recent).count(), 1);
    }

    #[test]
    fn java_lists_split_on_unescaped_semicolons() {
        assert_eq!(
            java_list(r"/invented/a.bib;/invented/b\;c.bib;;C:\\invented\\d.bib"),
            ["/invented/a.bib", "/invented/b;c.bib", r"C:\invented\d.bib"]
        );
        assert!(java_list("").is_empty());
    }

    #[test]
    fn reads_jabref_lists_from_the_linux_preference_file() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!DOCTYPE map SYSTEM "http://java.sun.com/dtd/preferences.dtd">
<map MAP_XML_VERSION="1.0">
  <entry key="recentDatabases" value="/invented/old.bib;/invented/thesis.bib"/>
  <entry key="fontSize" value="9"/>
  <entry key="lastEdited" value="/invented/Tom &amp; Ann.bib"/>
</map>"#;
        assert_eq!(
            java_xml_values(xml, &JABREF_KEYS),
            ["/invented/Tom & Ann.bib", "/invented/old.bib;/invented/thesis.bib"]
        );
    }

    #[test]
    fn reads_jabref_lists_from_the_mac_property_list() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>/</key><dict>
    <key>org/</key><dict>
      <key>other/</key><dict><key>lastEdited</key><string>/invented/not-jabref.bib</string></dict>
      <key>jabref/</key><dict>
        <key>recentDatabases</key><string>/Users/invented/old.bib</string>
        <key>lastEdited</key><string>/Users/invented/thesis.bib</string>
        <key>gui/</key><dict><key>lastEdited</key><string>/invented/deeper.bib</string></dict>
      </dict>
    </dict>
  </dict>
</dict></plist>"#;
        assert_eq!(
            plist_values(xml, &["/", "org/", "jabref/"], &JABREF_KEYS),
            ["/Users/invented/thesis.bib", "/Users/invented/old.bib"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_the_libraries_jabref_has_open() {
        let home = tempfile::tempdir().unwrap();
        let thesis = home.path().join("thesis.bib");
        let notes = home.path().join("notes.BIB");
        std::fs::write(&thesis, "@book{a, title={Invented}}").unwrap();
        std::fs::write(&notes, "").unwrap();
        std::fs::write(home.path().join("draft.tex"), "").unwrap();
        let prefs = home.path().join(".java/.userPrefs/org/jabref");
        std::fs::create_dir_all(&prefs).unwrap();
        let place = |name: &str| home.path().join(name).display().to_string();
        std::fs::write(
            prefs.join("prefs.xml"),
            format!(
                r#"<map><entry key="lastEdited" value="{};{}"/><entry key="recentDatabases" value="{};{};relative.bib;{}"/></map>"#,
                place("thesis.bib"),
                place("gone.bib"),
                place("draft.tex"),
                place("thesis.bib"),
                place("notes.BIB"),
            ),
        )
        .unwrap();
        let found: Vec<PathBuf> = jabref_files_in(home.path())
            .into_iter()
            .map(|found| found.path)
            .collect();
        assert_eq!(found, [thesis, notes]);
        assert!(jabref_files_in(&home.path().join("nobody")).is_empty());
    }

    #[test]
    fn decodes_the_windows_registry_spelling() {
        assert_eq!(windows_java_string("recentDatabases"), "recent/Databases");
        let path = r"C:\Users\Invented\Été refs.bib;D:\b.bib";
        assert_eq!(java_from_windows(&windows_java_string(path)), path);
        let output = "\r\nHKEY_CURRENT_USER\\Software\\JavaSoft\\Prefs\\org\\jabref\r\n    last/Edited    REG_SZ    /C:///Users//thesis.bib\r\n";
        assert_eq!(
            reg_value(output).map(|value| java_from_windows(&value)).as_deref(),
            Some(r"C:\Users\thesis.bib")
        );
    }
}
