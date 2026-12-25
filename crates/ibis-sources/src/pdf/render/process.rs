//! A renderer owns the immutable PDF snapshot for one automatic replay after
//! a broken pipe. Each exchange is serialized, including both pipe workers.
use super::*;
use crate::child::ceiling::Ceiling;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub const OPEN_TIME: Duration = Duration::from_secs(15);
const PAGE_TIME: Duration = Duration::from_secs(5);
const MEMORY: u64 = 1536 * 1024 * 1024;
static LIVE: AtomicUsize = AtomicUsize::new(0);
const MAX_CHILDREN: usize = 4;

struct Slot;
impl Slot {
    fn reserve() -> Result<Self, RenderError> {
        if LIVE.fetch_add(1, Ordering::AcqRel) < MAX_CHILDREN {
            Ok(Slot)
        } else {
            LIVE.fetch_sub(1, Ordering::Release);
            Err(RenderError::Busy)
        }
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::Release);
    }
}

struct Process {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
    ceiling: Ceiling,
    _slot: Slot,
    id: u64,
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        // The unreaped child leads its own group. Close inherited pipes too.
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(child.id() as i32),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            stop(&mut self.child);
        }
    }
}

enum Failure {
    Crash,
    Refused(RenderError),
}

impl From<io::Error> for Failure {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset => Self::Crash,
            _ => Self::Refused(RenderError::Damaged),
        }
    }
}

pub struct Output {
    pub reply: Reply,
    pub bytes: Vec<u8>,
}

impl Process {
    fn start(command: &mut Command, memory: u64) -> Result<Self, RenderError> {
        let slot = Slot::reserve()?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
            super::super::inheritance::restrict(command).map_err(|_| RenderError::Unavailable)?;
        }
        Ceiling::prepare(command);
        let mut child = command.spawn().map_err(|_| RenderError::Unavailable)?;
        let (Some(input), Some(output), Ok(ceiling)) = (
            child.stdin.take(),
            child.stdout.take(),
            Ceiling::start(&child, Some(memory)),
        ) else {
            stop(&mut child);
            return Err(RenderError::Unavailable);
        };
        Ok(Self {
            child,
            input,
            output,
            ceiling,
            _slot: slot,
            id: 0,
        })
    }

    fn exchange(
        &mut self,
        request: &Request,
        bytes: &[u8],
        pages: u32,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Output, Failure> {
        self.id += 1;
        let id = self.id;
        let Self {
            child,
            input,
            output,
            ceiling,
            ..
        } = self;
        thread::scope(|scope| {
            let (send, recv) = mpsc::channel();
            let writer = send.clone();
            let start = || {
                thread::Builder::new().spawn_scoped(scope, move || {
                    let result = write_frame(input, id, request, bytes, REQUEST_LIMIT);
                    let _ = writer.send(result.map(|_| None));
                })?;
                thread::Builder::new().spawn_scoped(scope, move || {
                    let _ = send.send(receive(output, id, request, pages).map(Some));
                })?;
                Ok::<_, io::Error>(())
            };
            let wait = || {
                start().map_err(|_| Failure::Refused(RenderError::ResourceLimit))?;
                let mut sent = false;
                let mut received = None;
                loop {
                    if cancelled() {
                        return Err(Failure::Refused(RenderError::Cancelled));
                    }
                    if Instant::now() >= deadline {
                        return Err(Failure::Refused(RenderError::Timeout));
                    }
                    if ceiling.exceeded(child) {
                        return Err(Failure::Refused(RenderError::ResourceLimit));
                    }
                    if sent && let Some(answer) = received.take() {
                        return Ok(answer);
                    }
                    match recv.recv_timeout(Duration::from_millis(5)) {
                        Ok(Ok(None)) => sent = true,
                        Ok(Ok(Some(answer))) => received = Some(answer),
                        Ok(Err(error)) => return Err(error.into()),
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Failure::Crash),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                }
            };
            let result = wait();
            // Terminate before scope joins either worker, even if both pipes are blocked.
            if result.is_err() {
                stop(child);
                if ceiling.was_exceeded() {
                    return Err(Failure::Refused(RenderError::ResourceLimit));
                }
            }
            result
        })
    }
}

/// The parent never accepts a child-selected size, page number or output type
/// without checking it against the pending command.
fn receive(input: &mut impl Read, id: u64, request: &Request, pages: u32) -> io::Result<Output> {
    let header = read_header::<Reply>(input, REPLY_LIMIT)?;
    let valid = match (request, &header.body) {
        (_, Reply::Failed(_)) => header.bytes == 0,
        (Request::Open, Reply::Opened { pages }) => (1..=super::super::MAX_PAGES).contains(pages),
        (Request::Page(n), Reply::Page(info)) => n == &info.page && info.valid(),
        (Request::Labels, Reply::Labels(labels)) => {
            labels.len() == pages as usize && labels.iter().flatten().all(|label| valid_label(label))
        }
        (Request::Outline, Reply::Outline(entries)) => {
            entries.len() <= MAX_OUTLINE
                && entries.iter().all(|b| {
                    (1..=pages).contains(&b.place.page)
                        && (0..=100_000_000).contains(&b.place.y)
                        && b.level < MAX_OUTLINE as u32
                        && b.title.len() <= 1024
                        && !b.title.contains(char::is_control)
                })
        }
        (Request::Text(_), Reply::Text(t)) => {
            t.chars.len() <= MAX_CHARS
                && t.chars.len() == t.text.chars().count()
                && t.chars
                    .iter()
                    .all(|ch| ch.font_size >= 0 && ch.rect.is_none_or(PreviewRect::valid))
                && t.runs.len() <= t.chars.len()
                && t.runs
                    .iter()
                    .all(|r| r.start < r.end && r.end as usize <= t.chars.len() && r.rect.valid())
                && t.runs.windows(2).all(|pair| pair[0].end <= pair[1].start)
        }
        (Request::Words(first, last), Reply::Words(pages)) => {
            pages.len() == (last - first + 1) as usize
                && pages
                    .iter()
                    .flatten()
                    .all(|text| text.len() <= 4 * MAX_CHARS && text.chars().count() <= MAX_CHARS)
        }
        (Request::Objects(_), Reply::Objects(objects)) => {
            objects.len() <= MAX_OBJECTS && objects.iter().all(|o| o.rect.valid())
        }
        (Request::Places(_, asked), Reply::Places(rects)) => {
            rects.len() <= asked.len() && rects.iter().copied().all(PreviewRect::valid)
        }
        (Request::Tile(tile), Reply::Pixels(rect)) => tile.clip == Some(*rect) && rect.byte_len() == Some(header.bytes),
        (Request::Export(_), Reply::Exported) => (5..=super::super::MAX_FILE_BYTES).contains(&(header.bytes as u64)),
        _ => false,
    };
    if header.id != id || !valid || (header.bytes != 0 && !matches!(header.body, Reply::Pixels(_) | Reply::Exported)) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = read_bytes(input, header.bytes)?;
    if header.body == Reply::Exported && !bytes.starts_with(b"%PDF-") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Output {
        reply: header.body,
        bytes,
    })
}

pub struct Renderer {
    program: PathBuf,
    library: Option<std::ffi::OsString>,
    snapshot: Arc<Vec<u8>>,
    process: Option<Process>,
    pages: u32,
    metadata: HashMap<u32, PageInfo>,
    restarted: bool,
    damaged: bool,
}

/// `IBIS_PDFIUM` as a child process gets it, which has no other environment.
pub(in crate::pdf) fn library() -> Option<std::ffi::OsString> {
    std::env::var_os("IBIS_PDFIUM").map(|path| {
        if path.is_empty() {
            path
        } else {
            std::path::absolute(path).unwrap_or_default().into_os_string()
        }
    })
}

impl Renderer {
    pub fn open(program: &Path, snapshot: Arc<Vec<u8>>, cancelled: &dyn Fn() -> bool) -> Result<Self, RenderError> {
        if snapshot.len() as u64 > super::super::MAX_FILE_BYTES {
            return Err(RenderError::TooLarge);
        }
        let mut renderer = Self {
            program: program.to_owned(),
            library: library(),
            snapshot,
            process: None,
            pages: 0,
            metadata: HashMap::new(),
            restarted: false,
            damaged: false,
        };
        renderer.call(Request::Open, cancelled)?;
        Ok(renderer)
    }

    pub fn pages(&self) -> u32 {
        self.pages
    }

    pub fn call(&mut self, mut request: Request, cancelled: &dyn Fn() -> bool) -> Result<Output, RenderError> {
        if self.damaged {
            return Err(RenderError::Damaged);
        }
        if cancelled() {
            return Err(RenderError::Cancelled);
        }
        if !request.valid(self.pages) {
            return Err(RenderError::Page);
        }
        let limit = if matches!(request, Request::Open | Request::Export(_) | Request::Labels) {
            OPEN_TIME
        } else {
            PAGE_TIME
        };
        let deadline = Instant::now() + limit;
        // Metadata belongs to the immutable snapshot. Even for a whole page,
        // establish the exact expected bitmap before accepting any raw bytes.
        match &mut request {
            Request::Page(n) => {
                let info = self.page(*n, deadline, cancelled)?;
                return Ok(Output {
                    reply: Reply::Page(info.clone()),
                    bytes: vec![],
                });
            }
            Request::Tile(tile) => {
                let info = self.page(tile.page, deadline, cancelled)?;
                tile.clip = Some(tile.layout(info)?.1);
            }
            _ => {}
        }
        self.execute(&request, deadline, cancelled)
    }

    fn page(&mut self, n: u32, deadline: Instant, cancelled: &dyn Fn() -> bool) -> Result<&PageInfo, RenderError> {
        if !self.metadata.contains_key(&n) {
            let Reply::Page(info) = self.execute(&Request::Page(n), deadline, cancelled)?.reply else {
                return Err(RenderError::Damaged);
            };
            self.metadata.insert(n, info);
        }
        self.metadata.get(&n).ok_or(RenderError::Page)
    }

    fn execute(
        &mut self,
        request: &Request,
        deadline: Instant,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Output, RenderError> {
        loop {
            if cancelled() {
                return Err(RenderError::Cancelled);
            }
            let result = if let Some(process) = &mut self.process {
                process.exchange(request, &[], self.pages, deadline, cancelled)
            } else {
                let mut command = Command::new(&self.program);
                command.arg(CHILD_ARGUMENT).env_clear();
                if let Some(path) = &self.library {
                    command.env("IBIS_PDFIUM", path);
                }
                #[cfg(windows)]
                if let Some(root) = std::env::var_os("SystemRoot") {
                    command.env("SystemRoot", root);
                }
                let mut process = Process::start(&mut command, MEMORY)?;
                let result = process.exchange(&Request::Open, &self.snapshot, 0, deadline, cancelled);
                if let Ok(Output {
                    reply: Reply::Opened { pages },
                    ..
                }) = &result
                {
                    if self.pages != 0 && self.pages != *pages {
                        return Err(RenderError::Damaged);
                    }
                    self.pages = *pages;
                    self.process = Some(process);
                    if !matches!(request, Request::Open) {
                        continue;
                    }
                }
                result
            };
            match result {
                Ok(Output {
                    reply: Reply::Failed(err),
                    ..
                }) => return Err(err),
                Ok(output) => return Ok(output),
                Err(failure) => {
                    self.process = None;
                    match failure {
                        Failure::Refused(err) => return Err(err),
                        Failure::Crash if !self.restarted => self.restarted = true,
                        Failure::Crash => {
                            self.damaged = true;
                            return Err(RenderError::Damaged);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
