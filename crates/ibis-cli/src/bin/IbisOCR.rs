//! The Windows page helper, as IbisOCR is on the Mac. The engine gives this
//! disposable process a PDF's bytes on stdin and one physical page number.
//! Windows' on-device recognition reads the page, or, given a width in pixels
//! too, the page is drawn as a PNG for previews. Other systems have their own
//! helper; this one refuses there.
#![allow(non_snake_case, reason = "The helper keeps the Mac helper's name.")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match windows_helper::run() {
        Some(()) => std::process::ExitCode::SUCCESS,
        None => std::process::ExitCode::FAILURE,
    }
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
mod windows_helper {
    use std::io::{Read, Write};
    use windows::Data::Pdf::{PdfDocument, PdfPage, PdfPageRenderOptions};
    use windows::Foundation::Rect;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat, BitmapRotation, BitmapTransform,
        ColorManagementMode, ExifOrientationMode,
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
    const MAX_PDF_BYTES: u64 = 512 * 1024 * 1024;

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
        let page = page(number)?;
        let mut stdout = std::io::stdout().lock();
        match width {
            Some(width) => stdout.write_all(&drawn(&page, width)?).ok()?,
            None => {
                let answer = serde_json::json!({"read": {"pages": 1, "text": [recognized(&page)?]}});
                serde_json::to_writer(&mut stdout, &answer).ok()?;
            }
        }
        stdout.flush().ok()
    }

    fn page(number: u32) -> Option<PdfPage> {
        let mut bytes = Vec::new();
        std::io::stdin().take(MAX_PDF_BYTES).read_to_end(&mut bytes).ok()?;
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

    /// The page drawn on white into a stream, `width` pixels wide and at most
    /// `height` pixels tall, cut from the top when it is taller.
    fn render(page: &PdfPage, width: u32, height: Option<u32>, png: bool) -> Option<IRandomAccessStream> {
        let size = page.Size().ok()?;
        if size.Width.is_nan() || size.Height.is_nan() || size.Width <= 0.0 || size.Height <= 0.0 {
            return None;
        }
        let options = PdfPageRenderOptions::new().ok()?;
        options.SetDestinationWidth(width).ok()?;
        let full = (width as f32 * size.Height / size.Width).ceil().max(1.0) as u32;
        let tall = height.unwrap_or(full);
        if full > tall {
            let shown = size.Width * tall as f32 / width as f32;
            options
                .SetSourceRect(Rect {
                    X: 0.0,
                    Y: 0.0,
                    Width: size.Width,
                    Height: shown,
                })
                .ok()?;
        }
        options.SetDestinationHeight(full.min(tall)).ok()?;
        if png {
            options.SetBitmapEncoderId(BitmapEncoder::PngEncoderId().ok()?).ok()?;
        }
        let stream = InMemoryRandomAccessStream::new().ok()?;
        page.RenderWithOptionsToStreamAsync(&stream, &options)
            .ok()?
            .join()
            .ok()?;
        stream.Seek(0).ok()?;
        Some(stream.into())
    }

    fn drawn(page: &PdfPage, width: u32) -> Option<Vec<u8>> {
        let stream = render(page, width, Some(width * MAX_ASPECT), true)?;
        let size = u32::try_from(stream.Size().ok()?).ok()?;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        reader.LoadAsync(size).ok()?.join().ok()?;
        let mut png = vec![0; size as usize];
        reader.ReadBytes(&mut png).ok()?;
        Some(png)
    }

    fn recognized(page: &PdfPage) -> Option<String> {
        let size = page.Size().ok()?;
        let longest = size.Width.max(size.Height);
        if longest.is_nan() || longest <= 0.0 {
            return None;
        }
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
        let side = READ_SIDE.min(OcrEngine::MaxImageDimension().ok()? as f32);
        let width = (size.Width * side / longest).ceil().max(1.0) as u32;
        let decoder = BitmapDecoder::CreateAsync(&render(page, width, None, false)?)
            .ok()?
            .join()
            .ok()?;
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
