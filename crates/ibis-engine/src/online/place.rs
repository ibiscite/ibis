//! Whether text says where someone keeps a file. That often holds their name,
//! so it never goes online, whichever system it is from.
use super::path;
use ibis_core::contract::EngineError;

/// The end of a file's name that makes a word with a slash a path, also where
/// TeX could mean the backslash.
const FILES: [&str; 58] = [
    "7z", "ai", "bak", "bbl", "bib", "bst", "cls", "csl", "csljson", "csv", "db", "doc", "docm", "docx", "dotx", "enl",
    "enw", "epub", "gif", "gz", "heic", "htm", "html", "ipynb", "jpeg", "jpg", "json", "log", "md", "mp3", "mp4",
    "nbib", "ods", "odp", "odt", "pdf", "png", "ppt", "pptx", "qmd", "ris", "rmd", "rtf", "sav", "sqlite", "sty",
    "svg", "tex", "tif", "tiff", "tsv", "txt", "typ", "xls", "xlsm", "xlsx", "xml", "zip",
];
/// The letters TeX writes as a command of their own, as in `Weierstra\ss`.
const LETTERS: [&str; 13] = ["AA", "AE", "L", "O", "OE", "aa", "ae", "i", "j", "l", "o", "oe", "ss"];

/// Refuses text that must not leave this computer, and says why.
pub(crate) fn may_leave(text: &str) -> Result<(), EngineError> {
    if is(text) || within(text) { Err(path()) } else { Ok(()) }
}

/// Text that starts as a path does, as a file manager or a terminal copies it.
pub(super) fn is(text: &str) -> bool {
    let text = unquoted(text.trim());
    placed(text) || text.starts_with(['/', '~']) || text.starts_with("./") || text.starts_with("../")
}

/// A path among other words, or one inside the folder someone works in. A
/// title can look like one too: a slash alone is no sign, a backslash is
/// unless it is plainly TeX.
fn within(text: &str) -> bool {
    text.split_whitespace().map(unquoted).any(|word| {
        placed(word)
            || word.starts_with('/') && word.matches('/').count() > 1
            || word.starts_with('~') && word.contains('/')
            || !address(word) && names_a_file(word)
    }) || backslashes(text)
        // A folder or a file can have spaces in its name.
        || !text.contains("://") && !address(unquoted(text)) && names_a_file(text)
}

fn unquoted(text: &str) -> &str {
    text.trim_start_matches(['"', '\'', '“', '‘', '<', '(', '[', '{'])
}

/// With a drive, a server or `file:` in front, and a name behind it: a title
/// can speak of the `C:\` prompt.
fn placed(text: &str) -> bool {
    let named = |rest: &str| {
        let word = rest.split_whitespace().next().unwrap_or_default();
        !rest.starts_with(char::is_whitespace) && word.contains(|c: char| c == '_' || c.is_alphanumeric())
    };
    match text.as_bytes() {
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => named(&text[3..]),
        [b'\\', b'\\', ..] => named(&text[2..]),
        _ => {
            let file = text.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("file:"));
            file && text[5..].starts_with(['/', '\\'])
        }
    }
}

/// A web address or a DOI, which can end as a file does.
fn address(word: &str) -> bool {
    word.contains("://") || word.contains("doi.org/") || word.starts_with("10.") || word.starts_with("www.")
}

fn names_a_file(text: &str) -> bool {
    let end = ['"', '\'', '”', '’', '>', ')', ']', '}', '.', ',', ';', ':', '?', '!'];
    let name = text.trim().trim_end_matches(end);
    let Some((name, kind)) = name.rsplit_once('.') else {
        return false;
    };
    let kind = kind.to_ascii_lowercase();
    // `.bib/.tex` names two kinds of file and no file.
    let named = !name.ends_with('/') && !name.ends_with(char::is_whitespace);
    kind == "cff" || named && name.contains(['/', '\\']) && FILES.contains(&kind.as_str())
}

/// A backslash that TeX does not account for: an accent, an escaped sign, a
/// command with braces, a letter such as `\ss`, a word that is one command, as
/// `\LaTeX` is, a drive on its own, or anything between `$`.
fn backslashes(text: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find(['\\', '$']) {
        let after = &rest[at + 1..];
        if rest[at..].starts_with('$') {
            rest = after.find('$').map_or(after, |end| &after[end + 1..]);
            continue;
        }
        let letters = after.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (command, next) = after.split_at(letters);
        let before = &text[..text.len() - after.len() - 1];
        let before = unquoted(before.rsplit(char::is_whitespace).next().unwrap_or_default());
        let first = before.is_empty();
        // The backslash that keeps a space behind a command ends the word.
        let word = after.split(char::is_whitespace).next().unwrap_or_default();
        let word = word.strip_suffix('\\').unwrap_or(word);
        rest = if command.is_empty() && next.starts_with(['"', '\'', '^', '`', '&', '%', '{', '}']) {
            &next[1..]
        } else if !command.is_empty() && first && !word.contains('\\') {
            next.strip_prefix('\\').unwrap_or(next)
        } else if matches!(before.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
            // A drive with no name behind it, or `placed` had found it.
            next
        } else if !command.is_empty() && next.starts_with('{')
            || LETTERS.contains(&command) && !next.starts_with(|c: char| c == '\\' || c.is_alphanumeric())
        {
            next
        } else {
            return true;
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_told_from_a_title() {
        for path in [
            r"C:\Users\ada\secret plan.pdf",
            "C:/secret",
            r"open C:\secret now",
            r"\\server\ada\secret plan",
            "//server/ada/secret plan",
            "/home/ada/secret plan",
            "Vale, A. (2020). /home/ada/secret plan. Invented Press.",
            "Vale, A. (2020). “C:/Users/ada/secret”.",
            "~/secret plan",
            "see ~ada/secret",
            "file:///home/ada/secret%20plan.pdf",
            r"thesis\Ada\private.txt",
            r"thesis\Ada\private.txt Vale 2020",
            r"thesis\private",
            r"notes\{draft}\private",
            r"notes\ss\private",
            "thesis/private.txt",
            "my thesis/secret plan.pdf",
            "CITATION.cff",
            "Read drafts/Ada/private.pdf tomorrow",
            "drafts/Secret.xlsx",
            "my drafts/secret plan.PPTX",
            "Vale 2020, scans/Ada.jpg",
            "Moss (2024), drafts/Ada/private.pdf, Vale",
            r"C:\.keys and more",
            r"thesis\ plan now",
            r"\server\private",
            r"\AdaDraft.pdf",
            r"Read \AdaDraft.pdf tomorrow",
            r"\Ada Draft.tex",
        ] {
            assert!(may_leave(path).is_err(), "{path}");
        }
        for title in [
            "Invented lanterns",
            "TCP/IP and other lanterns",
            "Lanterns and/or tides, 1931/32",
            "Lanterns and / or tides",
            "U.S./U.K. lanterns and Node.js/React.js",
            "A history of the .bib and .pdf file",
            "C: a language for lanterns",
            "File: a history of keeping",
            "10.1234/secret.pdf",
            "https://example.org/home/ada/lanterns.pdf",
            r#"H\"older, G\'omez and Weierstra\ss on tides"#,
            r"\textit{Lanterns} \& tides at 5\%",
            r"The limit $\alpha\to\infty$ of lanterns",
            "Lanterns for $5 or $6",
            r"The use of \LaTeX in publishing",
            r"\LaTeX\ and (\TeX) for lanterns",
            r"The C:\ prompt",
            r"C:\ and other prompts",
            "The .bib/.tex formats of old",
            "See https://example.org/lanterns.pdf, 1931",
            "Lanterns. doi.org/10.1234/tides.pdf 2020",
        ] {
            assert!(may_leave(title).is_ok(), "{title}");
        }
    }
}
