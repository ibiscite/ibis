//! One isolated PDFium instance per document. No library, settings or network.
mod page;
use ibis_sources::pdf::{MAX_FILE_BYTES, MAX_PAGES, render::*};
use page::Page;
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

pub(crate) fn library() -> Option<PathBuf> {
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
    // Homebrew and Nix put a link to `ibis` on the PATH, which the Mac reports
    // as the program itself. The library sits beside the real one.
    #[cfg(unix)]
    let exe = exe.canonicalize().ok()?;
    let dir = exe.parent()?;
    #[cfg(target_os = "macos")]
    if dir.ends_with("Contents/MacOS") {
        return Some(dir.parent()?.join("Frameworks").join(name));
    }
    Some(dir.join(name))
}

pub(crate) fn open<'a>(pdfium: &'a Pdfium, bytes: &'a [u8]) -> Result<PdfDocument<'a>, RenderError> {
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
    write_frame(out, header.id, &Reply::Opened { pages }, &[], REPLY_LIMIT)?;
    let mut id = header.id;
    loop {
        let header = match read_header::<Request>(input, REQUEST_LIMIT) {
            Ok(header) => header,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        };
        if header.id <= id || header.bytes != 0 || matches!(header.body, Request::Open) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        id = header.id;
        let (reply, bytes) = if header.body.valid(pages) {
            answer(&pdfium, &document, header.body).unwrap_or_else(|error| (Reply::Failed(error), vec![]))
        } else {
            (Reply::Failed(RenderError::Page), vec![])
        };
        write_frame(out, id, &reply, &bytes, REPLY_LIMIT)?;
    }
}

fn answer(pdfium: &Pdfium, doc: &PdfDocument, request: Request) -> Result<(Reply, Vec<u8>), RenderError> {
    let reply = match request {
        Request::Open => return Err(RenderError::Damaged),
        Request::Page(n) => Reply::Page(Page::load(doc, n)?.info),
        // A page that cannot be read has no label to show either.
        Request::Labels => Reply::Labels(
            doc.pages()
                .as_range()
                .map(|n| page::label(&doc.pages().get(n).ok()?))
                .collect(),
        ),
        Request::Text(n) => Reply::Text(Page::load(doc, n)?.text()?),
        Request::Words(first, last) => {
            Reply::Words((first..=last).map(|n| Page::load(doc, n).ok()?.words().ok()).collect())
        }
        Request::Objects(n) => Reply::Objects(Page::load(doc, n)?.objects()?),
        Request::Places(n, rects) => Reply::Places(Page::load(doc, n)?.places(&rects)),
        Request::Outline => Reply::Outline(page::outline(doc)?),
        Request::Tile(tile) => return Page::load(doc, tile.page)?.render(tile),
        Request::Export(pages) => {
            let mut exported = pdfium.create_new_pdf().map_err(|_| RenderError::ResourceLimit)?;
            let indices = pages.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            exported
                .pages_mut()
                .copy_pages_from_document(doc, &indices, 0)
                .map_err(|_| RenderError::Page)?;
            if exported.pages().len() as usize != pages.len() {
                return Err(RenderError::Page);
            }
            let mut output = Export::default();
            exported
                .save_to_writer(&mut output)
                .map_err(|_| RenderError::ResourceLimit)?;
            return Ok((Reply::Exported, output.0));
        }
    };
    Ok((reply, vec![]))
}

#[derive(Default)]
struct Export(Vec<u8>);

impl io::Write for Export {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len().saturating_add(bytes.len()) as u64 > MAX_FILE_BYTES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.try_reserve(bytes.len()).map_err(io::Error::other)?;
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
