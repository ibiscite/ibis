//! Public SDK AX/CF signatures only. The closed attribute enum prevents content
//! reads; none of these objects is formatted, serialized, logged or sent. The
//! selection calls are the one exception: three fixed attributes
//! of the focused control, whose text goes only to the picker's search.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use ibis_core::destination::CopyReason;
use objc2::rc::Retained;
use objc2_app_kit::NSRunningApplication;
use objc2_core_foundation::{CFBoolean, CFGetTypeID, CFRetained, CFString, CFType};
use objc2_foundation::NSThread;

use super::super::secure_input;
use super::{
    Attribute, FINAL_SELECTION_LIMIT, Identity, PASTING, Provider, Reply, SELECTION_LIMIT, SelectedText, Selection,
    capture_reason, claim_process, diagnostics, missing_identity_attribute, opening_selection, proved_control, query,
    range_length, refused_because, same_live_process, selection_error,
};

mod trust;
use trust::Check;
pub(in crate::paste::macos) use trust::{any_access, request_trust, trusted};

// SAFETY: AXUIElement.h declares AXError=int32_t and pid_t=int.
// AXUIElementRef/CFTypeRef/CFStringRef are opaque CF pointers. Copy/Create
// results are +1 owned; GetPid writes only to the supplied local output.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateSystemWide() -> *const c_void;
    fn AXUIElementGetTypeID() -> usize;
    fn AXUIElementGetPid(element: *const c_void, pid: *mut i32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXUIElementSetMessagingTimeout(element: *const c_void, seconds: f32) -> i32;
    fn AXUIElementSetAttributeValue(element: *const c_void, attribute: *const c_void, value: *const c_void) -> i32;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetType(value: *const c_void) -> u32;
    fn AXValueGetValue(value: *const c_void, kind: u32, output: *mut c_void) -> u8;
}

/// `kAXValueTypeCFRange` in AXValue.h.
const AX_VALUE_CF_RANGE: u32 = 4;

/// CFRange in CFBase.h: two CFIndex values.
#[repr(C)]
struct AxRange {
    location: isize,
    length: isize,
}

#[derive(Clone)]
struct Element(CFRetained<CFType>, bool);

impl Element {
    fn ptr(&self) -> *const c_void {
        CFRetained::as_ptr(&self.0).as_ptr().cast()
    }

    /// Only passed +1 Copy/Create results, never borrowed provider pointers.
    fn owned(value: *const c_void) -> Option<CFRetained<CFType>> {
        let pointer = NonNull::new(value.cast_mut().cast::<CFType>())?;
        // SAFETY: The SDK Copy/Create result is a non-null +1 CF object.
        Some(unsafe { CFRetained::from_raw(pointer) })
    }
}

impl Drop for Element {
    fn drop(&mut self) {
        if self.1 {
            // SAFETY: This is the live system object. SDK timeout=0 restores
            // the process default after this bounded operation, on all exits.
            unsafe { AXUIElementSetMessagingTimeout(self.ptr(), 0.0) };
        }
    }
}

impl PartialEq for Element {
    fn eq(&self, other: &Self) -> bool {
        // The safe binding uses CFEqual, never CFCopyDescription/Debug.
        self.0 == other.0
    }
}

/// The only attributes the selection read may name.
#[derive(Clone, Copy)]
enum SelectionAttribute {
    Subrole,
    Range,
    Text,
}

struct Native {
    access: Check,
    // A denied optional selection read must also invalidate this capture.
    denied: Cell<bool>,
    application: RefCell<Option<Element>>,
    missing_identity: RefCell<Option<i32>>,
    activation_process: Option<Retained<NSRunningApplication>>,
}

impl Native {
    fn new(access: Check, activation_process: Option<Retained<NSRunningApplication>>) -> Self {
        Self {
            access,
            denied: Cell::new(false),
            application: RefCell::default(),
            missing_identity: RefCell::default(),
            activation_process,
        }
    }

    // AXUIElement.h: the preflight is advisory. An app can still refuse
    // an individual request with kAXErrorAPIDisabled (AXError.h).
    fn check_denial(&self, error: i32) -> bool {
        if error == -25211 && matches!(self.access, Check::WithOptions(_)) {
            self.denied.set(true);
        }
        self.denied.get()
    }

    fn selection_value(
        &self,
        element: &Element,
        attribute: SelectionAttribute,
        deadline: Instant,
    ) -> Reply<CFRetained<CFType>> {
        let started = self.elapsed();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || self.denied.get() {
            return Reply::Failed;
        }
        // SAFETY: Retained AX object and strictly positive finite timeout.
        if unsafe { AXUIElementSetMessagingTimeout(element.ptr(), remaining.as_secs_f32()) } != 0 {
            return Reply::Failed;
        }
        let name = CFString::from_static_str(match attribute {
            SelectionAttribute::Subrole => "AXSubrole",
            SelectionAttribute::Range => "AXSelectedTextRange",
            SelectionAttribute::Text => "AXSelectedText",
        });
        let mut value = std::ptr::null();
        // SAFETY: Both inputs live through the call and the initialized local
        // receives the SDK's retained result. Only this closed selection set.
        let error = unsafe {
            AXUIElementCopyAttributeValue(element.ptr(), CFRetained::as_ptr(&name).as_ptr().cast(), &mut value)
        };
        diagnostics::ax(error, self.elapsed().saturating_sub(started));
        let owned = Element::owned(value);
        if self.check_denial(error) {
            return Reply::Failed;
        }
        match selection_error(error) {
            Reply::Value(()) => owned.map_or(Reply::Failed, Reply::Value),
            Reply::NoValue => Reply::NoValue,
            Reply::Unsupported => Reply::Unsupported,
            Reply::TooLong | Reply::Failed => Reply::Failed,
        }
    }

    fn check_activation_process(&self, pid: i32) -> Result<&Retained<NSRunningApplication>, CopyReason> {
        let original = self.activation_process.as_ref().ok_or(CopyReason::PasteUnavailable)?;
        let current = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
        let terminated = original.isTerminated() || current.as_ref().is_some_and(|process| process.isTerminated());
        if original.processIdentifier() != pid || !same_live_process(original.as_ref(), current.as_deref(), terminated)
        {
            diagnostics::owner(false);
            return Err(CopyReason::TargetChanged);
        }
        Ok(original)
    }
}

// NSRunningApplication equality identifies a live instance, unlike a reusable
// PID. Retain the instance even if the write fails; never retry it in a loop.
thread_local! {
    static MANUAL_PROCESSES: RefCell<Vec<Retained<NSRunningApplication>>> = const { RefCell::new(Vec::new()) };
}

impl Provider for Native {
    type Element = Element;
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn elapsed(&self) -> std::time::Duration {
        super::super::safety::elapsed()
    }
    fn trusted(&self) -> bool {
        let granted = self.access.granted();
        if !granted && matches!(self.access, Check::WithOptions(_)) {
            self.denied.set(true);
        }
        granted && !self.denied.get()
    }
    fn system(&self) -> Result<Element, CopyReason> {
        // SAFETY: Create returns a +1 system-wide AX object, checked non-null.
        Element::owned(unsafe { AXUIElementCreateSystemWide() })
            .map(|value| Element(value, true))
            .ok_or(CopyReason::PasteUnavailable)
    }
    fn read(&self, element: &Element, attribute: Attribute, deadline: Instant) -> Result<Element, CopyReason> {
        let started = self.elapsed();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CopyReason::PasteUnavailable);
        }
        // SAFETY: Retained AX object and strictly positive finite timeout.
        // On a system object the SDK sets this process's default timeout;
        // every subsequent queried object also gets its remaining budget.
        let error = unsafe { AXUIElementSetMessagingTimeout(element.ptr(), remaining.as_secs_f32()) };
        if error != 0 {
            diagnostics::stage("ax.messaging_timeout");
            diagnostics::ax(error, self.elapsed().saturating_sub(started));
            return Err(CopyReason::PasteUnavailable);
        }
        let name = match attribute {
            Attribute::Application => "AXFocusedApplication",
            Attribute::FocusedWindow => "AXFocusedWindow",
            Attribute::FocusedElement => "AXFocusedUIElement",
            Attribute::Window => "AXWindow",
            Attribute::TopLevel => "AXTopLevelUIElement",
        };
        let name = CFString::from_static_str(name);
        let mut value = std::ptr::null();
        // SAFETY: Both inputs live through the call and the initialized local
        // receives the SDK's retained result. Only the closed identity allowlist.
        let error = unsafe {
            AXUIElementCopyAttributeValue(element.ptr(), CFRetained::as_ptr(&name).as_ptr().cast(), &mut value)
        };
        diagnostics::ax(error, self.elapsed().saturating_sub(started));
        let owned = Element::owned(value);
        if error != 0 {
            // The only retryable absence is an unsupported/no-value document
            // or surface relation. Messaging failures and malformed data never
            // opt a process in. No attribute enumeration or content inspection.
            if missing_identity_attribute(attribute, error) {
                self.missing_identity.replace(self.pid(element).ok());
            }
            // Missing/invalid attributes and failed messaging are unavailable
            // evidence, not proof that the captured app/window changed.
            return Err(if !self.check_denial(error) && self.trusted() {
                CopyReason::PasteUnavailable
            } else {
                CopyReason::AccessibilityRequired
            });
        }
        let value = owned.ok_or(CopyReason::PasteUnavailable)?;
        // SAFETY: A non-null CF object; reject a malformed attribute type
        // before using the result as an AXUIElement.
        if CFGetTypeID(Some(&value)) != unsafe { AXUIElementGetTypeID() } {
            diagnostics::stage("ax.invalid_type");
            return Err(CopyReason::PasteUnavailable);
        }
        let element = Element(value, false);
        if attribute == Attribute::Application {
            self.application.replace(Some(element.clone()));
        }
        Ok(element)
    }
    fn pid(&self, element: &Element) -> Result<i32, CopyReason> {
        let started = self.elapsed();
        let mut pid = 0;
        // SAFETY: Retained, type-checked AX object and valid local pid output.
        let error = unsafe { AXUIElementGetPid(element.ptr(), &mut pid) };
        diagnostics::ax(error, self.elapsed().saturating_sub(started));
        if error != 0 || pid <= 0 {
            diagnostics::stage("ax.owner");
            Err(CopyReason::PasteUnavailable)
        } else {
            Ok(pid)
        }
    }

    fn secure_typing(&self) -> Option<bool> {
        secure_input::enabled()
    }

    fn password_field(&self, element: &Element, deadline: Instant) -> Reply<bool> {
        match self.selection_value(element, SelectionAttribute::Subrole, deadline) {
            Reply::Value(value) => value.downcast_ref::<CFString>().map_or(Reply::Failed, |subrole| {
                Reply::Value(subrole.to_string() == "AXSecureTextField")
            }),
            Reply::NoValue => Reply::NoValue,
            Reply::Unsupported => Reply::Unsupported,
            Reply::TooLong | Reply::Failed => Reply::Failed,
        }
    }

    fn selected_length(&self, element: &Element, deadline: Instant) -> Reply<usize> {
        let value = match self.selection_value(element, SelectionAttribute::Range, deadline) {
            Reply::Value(value) => value,
            Reply::NoValue => return Reply::NoValue,
            Reply::Unsupported => return Reply::Unsupported,
            Reply::TooLong | Reply::Failed => return Reply::Failed,
        };
        let pointer: *const c_void = CFRetained::as_ptr(&value).as_ptr().cast();
        let mut range = AxRange { location: 0, length: 0 };
        // SAFETY: The value is retained, checked to be an AXValue holding a
        // CFRange before its fixed-size contents are written to the local.
        let read = unsafe {
            CFGetTypeID(Some(&value)) == AXValueGetTypeID()
                && AXValueGetType(pointer) == AX_VALUE_CF_RANGE
                && AXValueGetValue(pointer, AX_VALUE_CF_RANGE, (&raw mut range).cast()) != 0
        };
        range_length(read, range.location, range.length)
    }

    fn selected_text(&self, element: &Element, limit: usize, deadline: Instant) -> Reply<String> {
        match self.selection_value(element, SelectionAttribute::Text, deadline) {
            Reply::Value(value) => match value.downcast_ref::<CFString>() {
                Some(text) if usize::try_from(text.length()).is_ok_and(|length| length <= limit) => {
                    Reply::Value(text.to_string())
                }
                Some(_) => Reply::TooLong,
                None => Reply::Failed,
            },
            Reply::TooLong => Reply::TooLong,
            Reply::NoValue => Reply::NoValue,
            Reply::Unsupported => Reply::Unsupported,
            Reply::Failed => Reply::Failed,
        }
    }

    fn enable_manual_accessibility(&self, pid: i32, deadline: Instant) -> Result<bool, CopyReason> {
        let Some(missing_owner) = *self.missing_identity.borrow() else {
            return Ok(false);
        };
        let Some(application) = self.application.borrow().clone() else {
            return Ok(false);
        };
        let matches = self.pid(&application)? == pid && missing_owner == pid;
        diagnostics::owner(matches);
        if !matches {
            return Err(CopyReason::TargetChanged);
        }
        // A TopLevel absence came from the focused control; require its owner
        // too, rather than letting a foreign nonactivating panel enable this app.
        if !self.trusted() {
            return Err(CopyReason::AccessibilityRequired);
        }
        let process = self.check_activation_process(pid)?;
        let claimed = MANUAL_PROCESSES.with(|processes| {
            let mut processes = processes.borrow_mut();
            processes.retain(|process| !process.isTerminated());
            claim_process(&mut processes, process.clone())
        });
        if !claimed {
            return Ok(false);
        }
        let started = self.elapsed();
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CopyReason::PasteUnavailable);
        }
        diagnostics::stage("ax.manual_accessibility");
        // SAFETY: Live application element obtained only from AXFocusedApplication,
        // verified against the allowed target process; bounded remaining timeout.
        let error = unsafe { AXUIElementSetMessagingTimeout(application.ptr(), remaining.as_secs_f32()) };
        diagnostics::ax(error, self.elapsed().saturating_sub(started));
        if error != 0 {
            return Err(CopyReason::PasteUnavailable);
        }
        let name = CFString::from_static_str("AXManualAccessibility");
        // The timeout preparation was another native call. Recheck the instance
        // retained before eligibility immediately before the sole foreign write.
        self.check_activation_process(pid)?;
        if Instant::now() >= deadline {
            return Err(CopyReason::PasteUnavailable);
        }
        diagnostics::manual_accessibility();
        // SAFETY: This is the sole foreign attribute write: a CFBoolean true on
        // the verified application element, once per live process and only after
        // paste eligibility and missing identity attributes. No content is read.
        let error = unsafe {
            AXUIElementSetAttributeValue(
                application.ptr(),
                CFRetained::as_ptr(&name).as_ptr().cast(),
                (CFBoolean::new(true) as *const CFBoolean).cast(),
            )
        };
        diagnostics::ax(error, self.elapsed().saturating_sub(started));
        if error != 0 {
            return Err(CopyReason::PasteUnavailable);
        }
        Ok(true)
    }
}

#[derive(Default)]
struct Saved {
    next: u32,
    window: Option<SavedWindow>,
}

#[derive(Clone)]
struct SavedWindow {
    token: u32,
    identity: Identity<Element>,
    access: Check,
}

thread_local! { static SAVED: RefCell<Saved> = RefCell::default(); }

fn saved_window(expected: Option<u32>) -> Result<SavedWindow, CopyReason> {
    if !NSThread::isMainThread_class() {
        return Err(CopyReason::PasteUnavailable);
    }
    SAVED.with_borrow(|saved| {
        let window = saved.window.as_ref().ok_or(CopyReason::PasteUnavailable)?;
        if Some(window.token) != expected {
            return Err(CopyReason::TargetChanged);
        }
        Ok(window.clone())
    })
}

/// Passive picker validation uses the same destination as the delivery proof.
pub fn captured_accessibility(token: Option<u32>) -> Result<(), CopyReason> {
    let check = saved_window(token)?.access;
    if check.granted() {
        Ok(())
    } else {
        Err(match check {
            Check::Legacy => CopyReason::NoPermission,
            Check::WithOptions(_) => CopyReason::AccessibilityRequired,
        })
    }
}

/// The retained paste window, without querying focus again. Only native site
/// reading on this main thread may borrow its AX identity.
pub(crate) fn captured_window(token: u32, pid: i32) -> Option<CFRetained<CFType>> {
    let saved = saved_window(Some(token)).ok()?;
    let native = Native::new(saved.access, None);
    let window = saved.identity.window;
    (native.trusted() && native.pid(&window).ok() == Some(pid)).then(|| window.0.clone())
}

// The control the last selection check proved, for the identity read that
// follows it in the same final check; any other read takes and drops it.
thread_local! { static PROVED: RefCell<Option<Element>> = const { RefCell::new(None) }; }

pub(in crate::paste::macos) fn capture(
    pid: i32,
    bundle: Option<&str>,
    eligible: Option<Retained<NSRunningApplication>>,
    opening: Option<u32>,
) -> Result<(u32, Selection, Option<SelectedText>), CopyReason> {
    if !NSThread::isMainThread_class() {
        return Err(CopyReason::PasteUnavailable);
    }
    // Reserve identity before IPC. Reentrant/newer capture cannot be
    // overwritten by this query when it eventually completes.
    let (token, original) = SAVED.with(|saved| {
        let mut saved = saved.borrow_mut();
        let original = saved
            .window
            .take()
            .filter(|window| Some(window.token) == opening)
            .map(|window| window.identity);
        saved.next = saved.next.checked_add(1).ok_or(CopyReason::PasteUnavailable)?;
        Ok((saved.next, original))
    })?;
    let may_activate = eligible.is_some();
    let provider = Native::new(Check::destination(bundle)?, eligible);
    let window = capture_reason(&provider, pid, may_activate)?;
    if opening.is_some() {
        let original = original.as_ref().ok_or(CopyReason::PasteUnavailable)?;
        if original.window != window.window || original.surface != window.surface {
            return Err(CopyReason::TargetChanged);
        }
    }
    // The same paste policy as the activation write, on a focus just proved.
    // A refusal or failure opens an empty search and stays unread for Enter.
    let (selection, search) = opening_selection(
        &provider,
        pid,
        may_activate,
        Instant::now() + SELECTION_LIMIT,
        original.as_ref(),
    )?;
    if provider.denied.get() {
        return Err(CopyReason::AccessibilityRequired);
    }
    SAVED.with(|saved| {
        let mut saved = saved.borrow_mut();
        if saved.next != token {
            return Err(CopyReason::PasteUnavailable);
        }
        saved.window = Some(SavedWindow {
            token,
            identity: window,
            access: provider.access,
        });
        Ok((token, selection, search))
    })
}

/// Why a paste just refused was refused, in the person's words.
pub(in crate::paste::macos) fn refused(pid: i32, token: Option<u32>, reason: CopyReason) -> CopyReason {
    let Ok(saved) = saved_window(token) else {
        return reason;
    };
    refused_because(
        &Native::new(saved.access, None),
        pid,
        reason,
        Instant::now() + SELECTION_LIMIT,
    )
}

pub(in crate::paste::macos) fn selection_unchanged(
    pid: i32,
    token: Option<u32>,
    expected: &Selection,
    deadline: Instant,
) -> Result<(), CopyReason> {
    let deadline = deadline.min(Instant::now() + FINAL_SELECTION_LIMIT);
    let proved = saved_window(token).and_then(|saved| {
        let provider = Native::new(saved.access, None);
        let proved = proved_control(&provider, pid, expected, deadline);
        if provider.denied.get() {
            return Err(CopyReason::AccessibilityRequired);
        }
        proved
    });
    PROVED.with(|control| control.replace(proved.as_ref().ok().cloned().flatten()));
    proved.map(|_| ())
}

pub(in crate::paste::macos) fn current(
    pid: i32,
    expected: Option<u32>,
    deadline: Instant,
    before_final_read: impl FnOnce() -> Result<(), CopyReason>,
    validate: impl FnOnce() -> Result<(), CopyReason>,
) -> Result<Option<u32>, CopyReason> {
    let proved = PROVED.with(RefCell::take);
    let SavedWindow {
        token,
        identity: captured,
        access,
    } = saved_window(expected)?;
    // No RefCell borrow across provider IPC: a newer/reentrant capture retires
    // this identity and is checked again after the bounded read.
    let current = query(
        &Native::new(access, None),
        pid,
        deadline.min(Instant::now() + PASTING.whole),
        PASTING,
        proved.as_ref(),
        before_final_read,
    );
    validate()?;
    let current = current?;
    let unchanged = SAVED.with(|saved| saved.borrow().window.as_ref().is_some_and(|now| now.token == token));
    let document_equal = current.window == captured.window;
    let surface_equal = current.surface == captured.surface;
    diagnostics::stage("focus.compare");
    diagnostics::equality(Some(document_equal), Some(surface_equal), None);
    Ok((unchanged && document_equal && surface_equal).then_some(token))
}
