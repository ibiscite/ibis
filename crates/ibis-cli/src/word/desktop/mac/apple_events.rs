//! Each sender waits on its own port. Sharing the process port stalls Word.
#![allow(unsafe_code)]

use super::{Problem, SCRIPT_TIMEOUT, ScriptKind, problem};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::NSRunningApplication;
use objc2_core_services::{AESendMessage, kAENeverInteract, kAEWaitReply};
use objc2_foundation::{NSAppleEventDescriptor as D, NSData, NSString, NSURL};
use std::{mem::MaybeUninit, ptr::NonNull, sync::mpsc, thread, time::Instant};

pub(super) type Result<T> = std::result::Result<T, Problem>;
pub(super) type Desc = Retained<D>;
type Code = &'static [u8; 4];

unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_port_allocate(task: u32, right: i32, name: *mut u32) -> i32;
    fn mach_port_insert_right(task: u32, name: u32, right: u32, kind: u32) -> i32;
    fn mach_port_destroy(task: u32, name: u32) -> i32;
    fn CFURLCopyFileSystemPath(url: *const NSURL, style: isize) -> *mut NSString;
}

pub(super) fn hfs(path: &str) -> Option<String> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path)).URLByResolvingSymlinksInPath()?;
    // SAFETY: NSURL and NSString bridge to CFURL and CFString. Copy returns +1.
    unsafe { Retained::from_raw(CFURLCopyFileSystemPath(&*url, 1)) }.map(|s| s.to_string())
}

struct Port(u32);
impl Port {
    fn new() -> Result<Self> {
        let mut name = 0;
        // SAFETY: name is writable. Allocate a receive right, then make a send right on it.
        unsafe {
            if mach_port_allocate(mach_task_self_, 1, &mut name) != 0 {
                return Err(Problem::Engine);
            }
            let port = Self(name);
            if mach_port_insert_right(mach_task_self_, name, name, 20) != 0 {
                return Err(Problem::Engine);
            }
            Ok(port)
        }
    }
}
impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: this sender owns both rights under this task-local name.
        unsafe {
            mach_port_destroy(mach_task_self_, self.0);
        }
    }
}

pub(super) fn code(c: Code) -> u32 {
    u32::from_be_bytes(*c)
}
pub(super) fn class(c: Code) -> Desc {
    D::descriptorWithTypeCode(code(c))
}
pub(super) fn choice(n: u32) -> Desc {
    D::descriptorWithEnumCode(n)
}
pub(super) fn number(n: i32) -> Desc {
    D::descriptorWithInt32(n)
}
pub(super) fn string(s: &str) -> Desc {
    D::descriptorWithString(&NSString::from_str(s))
}
pub(super) fn boolean(on: bool) -> Desc {
    D::descriptorWithBoolean(on.into())
}
pub(super) fn app() -> Desc {
    D::nullDescriptor()
}
pub(super) fn record(key: Code, value: &Desc) -> Desc {
    let r = D::recordDescriptor();
    r.setDescriptor_forKeyword(value, code(key));
    r
}
pub(super) fn spec(want: Code, form: Code, data: &Desc, from: &Desc) -> Result<Desc> {
    let r = record(b"want", &class(want));
    r.setDescriptor_forKeyword(&choice(code(form)), code(b"form"));
    r.setDescriptor_forKeyword(data, code(b"seld"));
    r.setDescriptor_forKeyword(from, code(b"from"));
    r.coerceToDescriptorType(code(b"obj ")).ok_or(Problem::Engine)
}
pub(super) fn prop(key: Code, from: &Desc) -> Result<Desc> {
    spec(b"prop", b"prop", &class(key), from)
}
pub(super) fn item(key: Code, index: i32, from: &Desc) -> Result<Desc> {
    spec(key, b"indx", &number(index), from)
}
pub(super) fn text(d: &Desc) -> Result<String> {
    if d.descriptorType() == code(b"type") && d.typeCodeValue() == code(b"msng") {
        return Ok(String::new());
    }
    d.stringValue().map(|s| s.to_string()).ok_or(Problem::Word(Some(-1700)))
}
pub(super) fn int(d: &Desc) -> Result<i32> {
    d.coerceToDescriptorType(code(b"long"))
        .map(|v| v.int32Value())
        .ok_or(Problem::Word(Some(-1700)))
}

#[derive(Clone, Copy)]
struct Target {
    pid: i32,
    deadline: Instant,
    kind: ScriptKind,
    width: usize,
}
pub(super) struct Sender {
    target: Target,
    port: Port,
}

fn first_live(mut apps: impl Iterator<Item = (i32, bool)>) -> Result<i32> {
    apps.find_map(|(pid, terminated)| (pid > 0 && !terminated).then_some(pid))
        .ok_or(Problem::NoDocument)
}

fn word_pid() -> Result<i32> {
    // After a restart the old Word can still be first in the list.
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str("com.microsoft.Word"));
    first_live((0..apps.count()).map(|i| {
        let app = apps.objectAtIndex(i);
        (app.processIdentifier(), app.isTerminated())
    }))
}

// Even an Apple Event whose receiver keeps resetting its timer must not block exit.
pub(super) fn run<T: Send + 'static>(
    pid: Option<i32>,
    kind: ScriptKind,
    width: usize,
    work: impl FnOnce(&Sender) -> Result<T> + Send + 'static,
) -> Result<T> {
    run_for(pid, kind, width, SCRIPT_TIMEOUT, work)
}

pub(super) fn run_for<T: Send + 'static>(
    pid: Option<i32>,
    kind: ScriptKind,
    width: usize,
    time: std::time::Duration,
    work: impl FnOnce(&Sender) -> Result<T> + Send + 'static,
) -> Result<T> {
    let deadline = Instant::now() + time;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let result = autoreleasepool(|_| {
                work(&Sender {
                    target: Target {
                        pid: pid.map_or_else(word_pid, Ok)?,
                        deadline,
                        kind,
                        width,
                    },
                    port: Port::new()?,
                })
            });
            let _ = tx.send(result);
        })
        .map_err(|_| Problem::Engine)?;
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => kind.timeout(),
            mpsc::RecvTimeoutError::Disconnected => Problem::Engine,
        })?
}

impl Sender {
    pub(super) fn within(&self, time: std::time::Duration) -> Result<Self> {
        Ok(Self {
            target: Target {
                deadline: Instant::now() + time,
                ..self.target
            },
            port: Port::new()?,
        })
    }

    pub(super) fn pid(&self) -> i32 {
        self.target.pid
    }

    pub(super) fn ordered(&self) -> Result<Self> {
        Ok(Self {
            target: Target {
                width: 1,
                ..self.target
            },
            port: Port::new()?,
        })
    }

    pub(super) fn event(&self, suite: Code, id: Code, params: &[(Code, &Desc)]) -> Result<Option<Desc>> {
        let target = D::descriptorWithProcessIdentifier(self.target.pid);
        let event = D::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
            code(suite),
            code(id),
            Some(&target),
            -1,
            0,
        );
        for &(k, v) in params {
            event.setParamDescriptor_forKeyword(v, code(k));
        }
        let port =
            D::descriptorWithDescriptorType_data(code(b"port"), Some(&NSData::with_bytes(&self.port.0.to_ne_bytes())))
                .ok_or(Problem::Engine)?;
        event.setAttributeDescriptor_forKeyword(&port, code(b"repp"));
        let mut reply = MaybeUninit::uninit();
        let ticks = (self
            .target
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            * 60.) as i64;
        if ticks < 1 {
            return Err(self.target.kind.timeout());
        }
        // SAFETY: the event stays alive and AESendMessage initializes reply on success.
        let status = unsafe {
            AESendMessage(
                event.aeDesc(),
                reply.as_mut_ptr(),
                (kAEWaitReply | kAENeverInteract) as i32,
                ticks,
            )
        };
        if status != 0 {
            return Err(problem(status.into(), self.target.kind));
        }
        // SAFETY: transfer the successful reply exactly once to Foundation.
        let reply = unsafe { D::initWithAEDescNoCopy(D::alloc(), NonNull::from(reply.assume_init_mut())) };
        if let Some(n) = reply.paramDescriptorForKeyword(code(b"errn"))
            && int(&n)? != 0
        {
            return Err(problem(n.int32Value().into(), self.target.kind));
        }
        Ok(reply.paramDescriptorForKeyword(code(b"----")))
    }
    pub(super) fn get(&self, obj: &Desc) -> Result<Desc> {
        self.event(b"core", b"getd", &[(b"----", obj)])?
            .ok_or(Problem::Word(Some(-1700)))
    }
    pub(super) fn count(&self, key: Code, obj: &Desc) -> Result<i32> {
        let d = self
            .event(b"core", b"cnte", &[(b"----", obj), (b"kocl", &class(key))])?
            .ok_or(Problem::Changed)?;
        int(&d)
    }
    pub(super) fn many<T: Send>(&self, n: usize, ask: impl Fn(&Sender, usize) -> Result<T> + Sync) -> Result<Vec<T>> {
        let width = self.target.width.clamp(1, 16).min(n);
        if width <= 1 {
            return (0..n).map(|i| autoreleasepool(|_| ask(self, i))).collect();
        }
        let target = self.target;
        let ask = &ask;
        thread::scope(|scope| {
            let mut workers = Vec::new();
            for start in 0..width {
                workers.push(
                    thread::Builder::new()
                        .spawn_scoped(scope, move || {
                            let sender = Sender {
                                target,
                                port: Port::new()?,
                            };
                            (start..n)
                                .step_by(width)
                                .map(|i| autoreleasepool(|_| Ok((i, ask(&sender, i)?))))
                                .collect::<Result<Vec<_>>>()
                        })
                        .map_err(|_| Problem::Engine)?,
                );
            }
            let mut answers = Vec::with_capacity(n);
            for worker in workers {
                answers.extend(worker.join().map_err(|_| Problem::Engine)??);
            }
            answers.sort_unstable_by_key(|a| a.0);
            Ok(answers.into_iter().map(|(_, v)| v).collect())
        })
    }
}

#[test]
fn word_restart_skips_dead_processes_and_keeps_the_binding() {
    let stale = [(-1, false), (0, false), (41, true)];
    assert_eq!(first_live(stale.into_iter()), Err(Problem::NoDocument));
    let pid = first_live(stale.into_iter().chain([(42, false), (43, false)])).unwrap();
    assert_eq!(pid, 42);
    assert_eq!(run(Some(pid), ScriptKind::Read, 1, |s| Ok(s.pid())), Ok(42));
}
