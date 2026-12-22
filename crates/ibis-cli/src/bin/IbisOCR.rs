//! The Windows and Linux page helper, as IbisMacOCR is on the Mac. The engine
//! gives this disposable process a PDF's bytes on stdin and one physical page
//! number. The page's words are recognized on this computer, or, given a
//! width in pixels too, the page is drawn as a PNG for previews. Windows uses
//! its own PDF and OCR; Linux uses Poppler's `pdftoppm` and Tesseract when
//! they are installed. Elsewhere this helper refuses.
#![allow(non_snake_case, reason = "The helper keeps the Mac helper's name.")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match windows_helper::run() {
        Some(()) => std::process::ExitCode::SUCCESS,
        None => std::process::ExitCode::FAILURE,
    }
}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    match linux_helper::run() {
        Some(()) => std::process::ExitCode::SUCCESS,
        None => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod linux_helper {
    use std::io::{self, Read, Seek, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// Widths the engine asks for; others are refused.
    const WIDTHS: std::ops::RangeInclusive<u32> = 200..=1600;
    /// The longest side of a page read for text, within what recognition takes.
    const READ_SIDE: u32 = 2400;
    /// The most PDF bytes taken from stdin.
    const MAX_PDF_BYTES: u64 = ibis_sources::pdf::MAX_FILE_BYTES;
    /// The most a drawn page or recognized text may be.
    const MAX_OUTPUT_BYTES: u64 = 64 * 1024 * 1024;
    /// Within the engine's own deadlines for a drawing and for reading.
    const DRAW_TIME: Duration = Duration::from_secs(9);
    const READ_TIME: Duration = Duration::from_secs(170);

    pub fn run() -> Option<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let number: u32 = arguments.first()?.parse().ok().filter(|&page| page > 0)?;
        let width = match arguments.len() {
            1 => None,
            2 => Some(
                arguments[1]
                    .parse::<u32>()
                    .ok()
                    .filter(|width| WIDTHS.contains(width))?,
            ),
            _ => return None,
        };
        let mut draw = Command::new(ibis_os::tools::find("pdftoppm")?);
        let mut stdout = io::stdout().lock();
        let ocr = if width.is_none() {
            let Some((program, languages)) = recognizer() else {
                return super::ocr_unavailable(&mut stdout);
            };
            Some((program, languages))
        } else {
            None
        };
        let mut pdf = tempfile::tempfile().ok()?;
        if io::copy(&mut io::stdin().take(MAX_PDF_BYTES + 1), &mut pdf).ok()? > MAX_PDF_BYTES {
            return None;
        }
        pdf.rewind().ok()?;
        draw.stdin(Stdio::from(pdf));
        draw.arg("-f").arg(number.to_string()).arg("-l").arg(number.to_string());
        draw.args(["-png", "-singlefile"]);
        match width {
            Some(width) => draw
                .arg("-scale-to-x")
                .arg(width.to_string())
                .args(["-scale-to-y", "-1"]),
            None => draw.arg("-scale-to").arg(READ_SIDE.to_string()),
        };
        let png = finished(draw.arg("-"), Instant::now() + DRAW_TIME)?;
        if let Some((program, languages)) = ocr {
            let mut image = tempfile::tempfile().ok()?;
            image.write_all(&png).ok()?;
            image.rewind().ok()?;
            drop(png);
            let mut read = Command::new(program);
            read.stdin(Stdio::from(image))
                .args(["stdin", "stdout", "-l", &languages]);
            let text = finished(&mut read, Instant::now() + READ_TIME)?;
            let text = String::from_utf8(text).ok()?;
            let answer = serde_json::json!({"read": {"pages": 1, "text": [text.trim()]}});
            serde_json::to_writer(&mut stdout, &answer).ok()?;
        } else {
            stdout.write_all(&png).ok()?;
        }
        stdout.flush().ok()
    }

    fn recognizer() -> Option<(std::path::PathBuf, String)> {
        let program = ibis_os::tools::find("tesseract")?;
        let installed = finished(
            Command::new(&program).stdin(Stdio::null()).arg("--list-langs"),
            Instant::now() + DRAW_TIME,
        )?;
        let language = std::env::var("IBIS_OCR_LANGUAGE").unwrap_or_default();
        let languages = ibis_os::tools::tesseract_languages(std::str::from_utf8(&installed).ok()?, &language)?;
        Some((program, languages))
    }

    /// The tool's standard output once it succeeds before `deadline`.
    fn finished(command: &mut Command, deadline: Instant) -> Option<Vec<u8>> {
        let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let mut stdout = child.stdout.take()?;
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            (&mut stdout)
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_end(&mut bytes)
                .ok()
                .map(|_| bytes)
        });
        loop {
            if let Some(status) = child.try_wait().ok()? {
                let bytes = reader.join().ok()??;
                return (status.success() && bytes.len() as u64 <= MAX_OUTPUT_BYTES).then_some(bytes);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn ocr_unavailable(out: &mut impl std::io::Write) -> Option<()> {
    serde_json::to_writer(&mut *out, &serde_json::json!({"refused": "unavailable"})).ok()?;
    out.flush().ok()
}

#[cfg(windows)]
mod windows_helper {
    use std::io::{Read, Write};
    use windows::Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions};
    use windows::Foundation::Rect;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapRotation,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataReader, DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};

    /// Widths the engine asks for; others are refused.
    const WIDTHS: std::ops::RangeInclusive<u32> = 200..=1600;
    /// A drawn page is at most this many times as tall as it is wide.
    const MAX_ASPECT: u32 = 8;
    /// The longest side of a page read for text, within what recognition takes.
    const READ_SIDE: f32 = 2400.0;
    /// Letters that make a page read upright enough to stop turning it.
    const ENOUGH_LETTERS: usize = 40;
    /// The most PDF bytes taken from stdin.
    const MAX_PDF_BYTES: u64 = ibis_sources::pdf::MAX_FILE_BYTES;

    pub fn run() -> Option<()> {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let number: u32 = arguments.first()?.parse().ok().filter(|&page| page > 0)?;
        let width = match arguments.len() {
            1 => None,
            2 => Some(
                arguments[1]
                    .parse::<u32>()
                    .ok()
                    .filter(|width| WIDTHS.contains(width))?,
            ),
            _ => return None,
        };
        // A helper launched outside the package cannot use Windows.Media.Ocr.
        // PDF rendering itself works in the ZIP too.
        if width.is_none() {
            windows::ApplicationModel::Package::Current().ok()?;
        }
        let page = page(number)?;
        let mut stdout = std::io::stdout().lock();
        match width {
            Some(width) => stdout.write_all(&drawn(&page, width)?).ok()?,
            None => {
                let Some(engine) = OcrEngine::TryCreateFromUserProfileLanguages().ok() else {
                    return super::ocr_unavailable(&mut stdout);
                };
                let answer = serde_json::json!({"read": {"pages": 1, "text": [recognized(&engine, &page)?]}});
                serde_json::to_writer(&mut stdout, &answer).ok()?;
            }
        }
        stdout.flush().ok()
    }

    fn page(number: u32) -> Option<PdfPage> {
        let mut bytes = Vec::new();
        std::io::stdin().take(MAX_PDF_BYTES + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_PDF_BYTES {
            return None;
        }
        let stream = InMemoryRandomAccessStream::new().ok()?;
        let writer = DataWriter::CreateDataWriter(&stream).ok()?;
        writer.WriteBytes(&bytes).ok()?;
        writer.StoreAsync().ok()?.join().ok()?;
        writer.FlushAsync().ok()?.join().ok()?;
        writer.DetachStream().ok()?;
        stream.Seek(0).ok()?;
        let document = PdfDocument::LoadFromStreamAsync(&stream).ok()?.join().ok()?;
        if number > document.PageCount().ok()? {
            return None;
        }
        document.GetPage(number - 1).ok()
    }

    /// Draws the page at `width` DIPs, taking the top of a taller page when
    /// `max_height` is set. Returns the stream and the requested height in DIPs.
    fn render(page: &PdfPage, width: u32, max_height: Option<u32>, png: bool) -> Option<(IRandomAccessStream, u32)> {
        let size = page.Size().ok()?;
        if size.Width.is_nan() || size.Height.is_nan() || size.Width <= 0.0 || size.Height <= 0.0 {
            return None;
        }
        let options = PdfPageRenderOptions::new().ok()?;
        options.SetDestinationWidth(width).ok()?;
        let full = (width as f32 * size.Height / size.Width).ceil().max(1.0) as u32;
        let height = full.min(max_height.unwrap_or(full));
        if full > height {
            let shown = size.Width * height as f32 / width as f32;
            options
                .SetSourceRect(Rect {
                    X: 0.0,
                    Y: 0.0,
                    Width: size.Width,
                    Height: shown,
                })
                .ok()?;
        }
        options.SetDestinationHeight(height).ok()?;
        if png {
            options.SetBitmapEncoderId(BitmapEncoder::PngEncoderId().ok()?).ok()?;
        }
        let stream = InMemoryRandomAccessStream::new().ok()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)
            .ok()?
            .join()
            .ok()?;
        stream.Seek(0).ok()?;
        Some((stream.into(), height))
    }

    fn drawn(page: &PdfPage, width: u32) -> Option<Vec<u8>> {
        let (mut stream, height) = render(page, width, Some(width * MAX_ASPECT), true)?;
        // Windows renders in device-independent pixels. The preview contract
        // uses the PNG's actual pixel dimensions.
        let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
        if decoder.PixelWidth().ok()? != width || decoder.PixelHeight().ok()? != height {
            let resized = InMemoryRandomAccessStream::new().ok()?;
            let encoder = BitmapEncoder::CreateForTranscodingAsync(&resized, &decoder)
                .ok()?
                .join()
                .ok()?;
            let transform = encoder.BitmapTransform().ok()?;
            transform.SetScaledWidth(width).ok()?;
            transform.SetScaledHeight(height).ok()?;
            transform.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
            encoder.FlushAsync().ok()?.join().ok()?;
            stream = resized.into();
        }
        let size = u32::try_from(stream.Size().ok()?).ok()?;
        if size as usize > ibis_sources::pdf::MAX_PAGE_IMAGE_BYTES {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        reader.LoadAsync(size).ok()?.join().ok()?;
        let mut png = vec![0; size as usize];
        reader.ReadBytes(&mut png).ok()?;
        Some(png)
    }

    fn recognized(engine: &OcrEngine, page: &PdfPage) -> Option<String> {
        let size = page.Size().ok()?;
        let longest = size.Width.max(size.Height);
        if longest.is_nan() || longest <= 0.0 {
            return None;
        }
        let side = READ_SIDE.min(OcrEngine::MaxImageDimension().ok()? as f32);
        let width = (size.Width * side / longest).ceil().max(1.0) as u32;
        let (stream, _) = render(page, width, None, false)?;
        let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
        // Papers turn wide tables and figures sideways, and scans come in
        // any way up. Upright first; the other turns only when it reads little.
        let mut best = String::new();
        for turn in [
            BitmapRotation::None,
            BitmapRotation::Clockwise90Degrees,
            BitmapRotation::Clockwise270Degrees,
            BitmapRotation::Clockwise180Degrees,
        ] {
            let transform = BitmapTransform::new().ok()?;
            transform.SetRotation(turn).ok()?;
            let bitmap = decoder
                .GetSoftwareBitmapTransformedAsync(
                    BitmapPixelFormat::Bgra8,
                    BitmapAlphaMode::Premultiplied,
                    &transform,
                    ExifOrientationMode::IgnoreExifOrientation,
                    ColorManagementMode::DoNotColorManage,
                )
                .ok()?
                .join()
                .ok()?;
            let result = engine.RecognizeAsync(&bitmap).ok()?.join().ok()?;
            let lines: Vec<String> = result
                .Lines()
                .ok()?
                .into_iter()
                .filter_map(|line| line.Text().ok().map(|text| text.to_string()))
                .collect();
            let text = lines.join(
                "
",
            );
            if letters(&text) > letters(&best) {
                best = text;
            }
            if letters(&best) >= ENOUGH_LETTERS {
                break;
            }
        }
        Some(best)
    }

    /// Letters and digits in words of two or more, which stray marks from
    /// sideways text rarely make.
    fn letters(text: &str) -> usize {
        text.split_whitespace()
            .filter(|word| word.chars().filter(|c| c.is_alphanumeric()).count() >= 2)
            .map(|word| word.chars().filter(|c| c.is_alphanumeric()).count())
            .sum()
    }
}
