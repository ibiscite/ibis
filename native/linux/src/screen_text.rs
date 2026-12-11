//! Search from Screen on Linux. GNOME's screenshot tool lets the person draw
//! the area, and Tesseract reads its words on this computer. The engine turns
//! the lines into a search, as it does for the Mac's and Windows' readers.
use crate::portal;
use gtk::gio;
use gtk::prelude::*;
use std::path::Path;

pub enum Failure {
    /// The person closed the screenshot tool: nothing to say.
    Cancelled,
    /// The desktop offers no screenshot tool to Ibis.
    NoCapture,
    /// Tesseract is not installed, or could not read the image.
    NoReader,
}

/// Let the person choose an area of the screen and read its lines.
pub async fn read(language: &str) -> Result<Vec<String>, Failure> {
    let uri = portal::screenshot().await.map_err(|failure| match failure {
        portal::Failure::Refused => Failure::Cancelled,
        portal::Failure::Unavailable => Failure::NoCapture,
    })?;
    let path = gio::File::for_uri(&uri).path().ok_or(Failure::NoCapture)?;
    recognize(&path, language).await
}

/// Read the lines of an image with Tesseract, in English and, when its data
/// is installed, the interface language.
pub async fn recognize(image: &Path, language: &str) -> Result<Vec<String>, Failure> {
    let installed = run(&["tesseract", "--list-langs"]).await.ok_or(Failure::NoReader)?;
    let languages = languages(&installed, language);
    let image = image.to_str().ok_or(Failure::NoReader)?;
    let text = run(&["tesseract", image, "stdout", "-l", &languages])
        .await
        .ok_or(Failure::NoReader)?;
    Ok(lines(&text))
}

async fn run(arguments: &[&str]) -> Option<String> {
    let arguments: Vec<&std::ffi::OsStr> = arguments.iter().map(|argument| argument.as_ref()).collect();
    let process = gio::Subprocess::newv(
        &arguments,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let (output, _) = process.communicate_utf8_future(None).await.ok()?;
    process.is_successful().then_some(output?.to_string())
}

/// Tesseract's names for the interface languages Ibis speaks.
fn tesseract_name(language: &str) -> Option<&'static str> {
    Some(match language.split(['-', '_']).next()? {
        "ar" => "ara",
        "es" => "spa",
        "ja" => "jpn",
        "zh" => "chi_sim",
        _ => return None,
    })
}

/// `eng`, plus the interface language when `tesseract --list-langs` names it.
fn languages(installed: &str, language: &str) -> String {
    let installed: Vec<&str> = installed.lines().skip(1).map(str::trim).collect();
    let mut chosen = vec!["eng"];
    if let Some(name) = tesseract_name(language).filter(|name| installed.contains(name)) {
        chosen.push(name);
    }
    chosen.join("+")
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_interface_language_when_installed() {
        let installed = "List of available languages in \"/usr/share/tesseract-ocr/5/tessdata/\" (3):\neng\njpn\nosd\n";
        assert_eq!(languages(installed, "ja"), "eng+jpn");
        assert_eq!(languages(installed, "es-ES"), "eng");
        assert_eq!(languages(installed, "en-US"), "eng");
    }

    #[test]
    fn keeps_the_words_of_each_line() {
        assert_eq!(
            lines("  Lantern   gardens \n\n\u{c}2024\n"),
            ["Lantern gardens", "2024"]
        );
    }
}
