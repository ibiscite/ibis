//! One isolated PDFium instance per document. No library, settings or network.
use ibis_sources::pdf::{MAX_FILE_BYTES, MAX_PAGES, render::*};
use pdfium_render::prelude::*;
use std::{io, path::PathBuf};

pub fn run() -> u8 {
    #[cfg(unix)]
    if limits().is_err() {
        return 1;
    }
    u8::from(serve(&mut io::stdin().lock(), &mut io::stdout().lock()).is_err())
}

// CPU seconds are cumulative for a process. The parent times each command
// independently, so a long reading session never exhausts a lifetime quota.
#[cfg(unix)]
fn limits() -> nix::Result<()> {
    use nix::sys::resource::{Resource, setrlimit};
    setrlimit(Resource::RLIMIT_CORE, 0, 0)?;
    #[cfg(target_os = "linux")]
    {
        let (soft, hard) = nix::sys::resource::getrlimit(Resource::RLIMIT_AS)?;
        let limit = hard.min(3 * 1024 * 1024 * 1024);
        setrlimit(Resource::RLIMIT_AS, soft.min(limit), limit)?;
    }
    Ok(())
}

fn library() -> Option<PathBuf> {
    let name = Pdfium::pdfium_platform_library_name();
    if let Some(path) = std::env::var_os("IBIS_PDFIUM") {
        let path = PathBuf::from(path);
        if path.as_os_str().is_empty() {
            return None;
        }
        let path = std::path::absolute(path).ok()?;
        return Some(if path.is_dir() { path.join(name) } else { path });
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    #[cfg(target_os = "macos")]
    if dir.ends_with("Contents/MacOS") {
        return Some(dir.parent()?.join("Frameworks").join(name));
    }
    Some(dir.join(name))
}

fn open<'a>(pdfium: &'a Pdfium, bytes: &'a [u8]) -> Result<PdfDocument<'a>, RenderError> {
    let document = pdfium.load_pdf_from_byte_slice(bytes, None).map_err(|err| match err {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => RenderError::Password,
        _ => RenderError::Damaged,
    })?;
    match document.pages().len() {
        n if n <= 0 => Err(RenderError::Damaged),
        n if n as u32 > MAX_PAGES => Err(RenderError::TooLarge),
        _ => Ok(document),
    }
}

fn serve(input: &mut impl io::Read, out: &mut impl io::Write) -> io::Result<()> {
    let header = read_header::<Request>(input, REQUEST_LIMIT)?;
    if !matches!(header.body, Request::Open) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let fail = |out: &mut _, error| write_frame(out, header.id, &Reply::Failed(error), &[], REPLY_LIMIT);
    if header.bytes as u64 > MAX_FILE_BYTES {
        return fail(out, RenderError::TooLarge);
    }
    let bytes = read_bytes(input, header.bytes)?;
    let Some(pdfium) = library()
        .and_then(|path| Pdfium::bind_to_library(path).ok())
        .map(Pdfium::new)
    else {
        return fail(out, RenderError::Unavailable);
    };
    let document = match open(&pdfium, &bytes) {
        Ok(document) => document,
        Err(error) => return fail(out, error),
    };
    let pages = document.pages().len() as u32;
    write_frame(out, header.id, &Reply::Opened { pages }, &[], REPLY_LIMIT)
}
