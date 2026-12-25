//! The macOS calls behind a paste. The identity-only AX, lifecycle and
//! secure-input FFI are isolated; other calls use safe objc2 bindings.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ibis_core::destination::CopyReason;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSPasteboard, NSRunningApplication, NSWorkspace};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventType, CGPreflightPostEventAccess,
};
use objc2_foundation::MainThreadMarker;

use super::capture::{Front, SelectedText};
use super::{
    DeliveryRequest, DeliveryTicket, Desk, InputPress, LastTarget, PendingPost, PostDesk, PostRequest, PostResult,
    Selection, check_input_since, checked_post,
};

/// What the app around the picker supplies to a macOS paste. Each call is
/// made where the paste made it before it moved here, so locks, threads and
/// deadlines are unchanged.
pub trait Host: Clone + Send + Sync + 'static {
    /// Queue `work` on the main thread; `false` if it cannot be queued.
    fn run_on_main(&self, work: impl FnOnce() + Send + 'static) -> bool;
    /// The capture and proofs this host's picker shares with every paste.
    fn last_target(&self) -> &LastTarget;
    /// Whether the picker window is hidden, read inline on the main thread
    /// without dispatching or waiting on it.
    fn picker_hidden(&self) -> bool;
    /// Open Settings on the paste permission guide.
    fn open_paste_guide(&self);
    /// The key that types V with ⌘ on the active layout, read on the main thread.
    fn paste_key(&self) -> Option<u16>;
    /// A native effect backed by a live service grant must still have its peer.
    fn delivery_active(&self) -> bool {
        true
    }
    /// The person's paste choice for `id` and whether paste is on, or `None`
    /// when either cannot be read.
    fn paste_choice(
        &self,
        id: &ibis_core::destination::AppId,
        identity: Option<&str>,
    ) -> Option<(Option<ibis_core::destination::AppPaste>, bool)>;
    /// The saved per-app choice, read again just before a paste posts.
    /// `None` for a host that keeps no per-app choices, so the one frozen
    /// with the copy stands.
    fn current_paste(
        &self,
        _id: &ibis_core::destination::AppId,
        _identity: Option<&str>,
    ) -> Option<Result<Option<ibis_core::destination::AppPaste>, CopyReason>> {
        None
    }
}

pub(super) mod diagnostics;
mod focus;
pub(crate) use focus::captured_window;
#[allow(unsafe_code)]
mod safety;
#[allow(unsafe_code)]
mod secure_input;

pub(super) fn stamp() -> super::SafetyStamp {
    safety::stamp()
}

pub(super) fn observe_write_stamp() -> (super::SafetyStamp, Option<diagnostics::Snapshot>) {
    let trace = diagnostics::Trace::new(None);
    let stamp = trace.with(|| {
        diagnostics::stage("lifecycle.write");
        safety::stamp()
    });
    (stamp, trace.snapshot())
}

pub fn accessibility_granted() -> bool {
    focus::trusted()
}

pub fn request_accessibility() {
    focus::request_trust();
}

/// Whether macOS is currently protecting keyboard input.
pub fn secure_input_enabled() -> bool {
    secure_input::enabled() == Some(true)
}

const ASK_LIMIT: Duration = Duration::from_millis(250);

/// The active app for output suggestions. Activation is not keyboard ownership.
fn active_application() -> Option<Retained<NSRunningApplication>> {
    safety::install();
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    if !app.isActive() || app.isTerminated() {
        return None;
    }
    Some(app)
}

fn app_front(app: &NSRunningApplication) -> Front {
    Front {
        id: app.bundleIdentifier().map(|id| id.to_string()),
        app_identity: app.bundleIdentifier().and_then(|id| {
            let path = app.bundleURL()?.path()?;
            super::capture::app_identity(super::System::Macos, &id.to_string(), &path.to_string())
        }),
        pid: app.processIdentifier(),
        window: None,
        focus_failure: None,
        name: app.localizedName().map(|name| name.to_string()),
        elevated: false,
        selection: Selection::Unknown,
        search: None,
    }
}

fn active_app() -> Option<Front> {
    active_application().as_deref().map(app_front)
}

/// The location binding to send with a policy lookup, without reading focus.
pub fn active_app_identity(expected_pid: i32) -> Option<String> {
    let active = active_app()?;
    (active.pid == expected_pid).then_some(active.app_identity).flatten()
}

/// Prove the original document and input surface without reading text.
pub fn opening_focus(expected_pid: i32) -> Option<u32> {
    if !CGPreflightPostEventAccess() || active_application()?.processIdentifier() != expected_pid {
        return None;
    }
    focus::capture(expected_pid, None, None).ok().map(|(token, _, _)| token)
}

/// Capture only a globally verified window owned by the active target. Ibis in
/// front keeps the old capture, so showing another Ibis window cannot replace it.
pub fn frontmost(host: &impl Host) -> Option<Front> {
    frontmost_for(host, None)
}

/// `capture::press_takes_target` for the app in front now.
pub fn press_takes_target() -> bool {
    let (Ok(own), Some(main)) = (i32::try_from(std::process::id()), MainThreadMarker::new()) else {
        return false;
    };
    let keyboard = NSApplication::sharedApplication(main)
        .keyWindow()
        .is_some_and(|window| window.isKeyWindow());
    let front = active_application().as_deref().map(|app| app.processIdentifier());
    super::capture::press_takes_target(front, own, keyboard)
}

/// An asynchronous policy read must still belong to the process the shell saw.
pub fn frontmost_for(host: &impl Host, expected: Option<(i32, u32)>) -> Option<Front> {
    let own = i32::try_from(std::process::id()).ok()?;
    let main = MainThreadMarker::new()?;
    let own_window_key = NSApplication::sharedApplication(main)
        .keyWindow()
        .is_some_and(|window| window.isKeyWindow());
    // Keep the very instance whose metadata and approval we inspect, before
    // either preference I/O or AX messaging can allow PID reuse.
    let process = active_application();
    let active = process.as_deref().map(app_front);
    if expected.is_some_and(|(pid, _)| active.as_ref().is_none_or(|front| front.pid != pid)) {
        return None;
    }
    let activation_allowed = !own_window_key
        && active
            .as_ref()
            .is_some_and(|front| front.pid != own && manual_accessibility_allowed(host, front));
    // Reading follows paste policy too: copy-only, refused and unapproved apps
    // are never asked for text, and paste off turns the whole feature off.
    capture_front(active, own, own_window_key, |pid| {
        let trace = diagnostics::Trace::new(None);
        // A grant acquired later cannot authorize this earlier presentation.
        let result = trace.with(|| {
            diagnostics::stage("capture.post_event");
            if !CGPreflightPostEventAccess() {
                return Err(CopyReason::NoPermission);
            }
            focus::capture(
                pid,
                process.filter(|_| activation_allowed),
                expected.map(|(_, token)| token),
            )
        });
        trace.remember_capture();
        result
    })
}

fn manual_accessibility_allowed(host: &impl Host, front: &Front) -> bool {
    use ibis_core::destination::{AppId, System};
    let Some(id) = &front.id else { return false };
    let id = AppId {
        system: System::Macos,
        id: id.clone(),
    };
    let Some((preference, enabled)) = host.paste_choice(&id, front.app_identity.as_deref()) else {
        return false;
    };
    manual_accessibility_policy(front, id, preference, enabled)
}

fn manual_accessibility_policy(
    front: &Front,
    id: ibis_core::destination::AppId,
    preference: Option<ibis_core::destination::AppPaste>,
    enabled: bool,
) -> bool {
    use ibis_core::destination::{Decision, PastePermission, System, Target, decide};
    // Activation follows paste policy, which pastes into unknown apps too. Refused classes, Copy only and paste-off never enable a provider.
    decide(
        &Target {
            system: System::Macos,
            app: Some(id),
            secure_field: false,
            elevated: front.elevated,
        },
        PastePermission {
            enabled,
            granted: true,
            app: preference,
        },
    ) == Decision::Paste
}

pub(super) fn capture_front(
    active: Option<Front>,
    own: i32,
    own_window_key: bool,
    capture_window: impl FnOnce(i32) -> Result<(u32, Selection, Option<SelectedText>), CopyReason>,
) -> Option<Front> {
    if own_window_key {
        // Ibis is itself nonactivating: NSWorkspace can still name the prior
        // external app. Return our PID so capture keeps that earlier target,
        // without reserving/clearing a new AX identity for our own picker.
        return Some(Front {
            id: None,
            app_identity: None,
            pid: own,
            window: None,
            focus_failure: None,
            name: None,
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        });
    }
    let mut front = active?;
    if front.pid != own {
        match capture_window(front.pid) {
            Ok((window, selection, search)) => {
                front.window = Some(window);
                front.focus_failure = None;
                front.selection = selection;
                front.search = search;
            }
            Err(reason) => {
                front.window = None;
                // No surface was ever proved. Keep actionable grant failures and
                // hidden typing, but do not call an unproven capture a changed target.
                front.focus_failure = Some(match reason {
                    CopyReason::NoPermission
                    | CopyReason::AccessibilityRequired
                    | CopyReason::SecureField
                    | CopyReason::SecureInput => reason,
                    _ => CopyReason::PasteUnavailable,
                });
            }
        }
    }
    Some(front)
}

/// Settings opens on the permission guide at most once per run.
static ASKED: AtomicBool = AtomicBool::new(false);

pub(super) struct Mac<H> {
    host: H,
    trace: diagnostics::Trace,
    started: Duration,
    began: Instant,
    stamp_unavailable: bool,
}

impl<H: Host> Mac<H> {
    pub(super) fn new(host: &H, proof: Option<&DeliveryTicket>, began: Instant) -> Self {
        Self {
            host: host.clone(),
            trace: diagnostics::Trace::new(proof.and_then(|p| p.captured()?.diagnostic.clone())),
            started: safety::elapsed(),
            began,
            stamp_unavailable: proof.is_some_and(|proof| proof.stamp.epoch == 0 || proof.stamp.epoch == u64::MAX),
        }
    }

    pub(super) fn complete(&self, outcome: &super::Delivered) {
        use super::Delivered;
        match outcome {
            Delivered::Pasted { .. } => self.trace.stage("posted"),
            // A delivery failure keeps its own lifecycle stage.
            Delivered::Copied {
                reason: super::CopiedReason::Delivery(_),
            } => {}
            Delivered::Copied {
                reason: super::CopiedReason::Decided(reason),
            } => {
                let stage = match reason {
                    CopyReason::AccessibilityRequired => Some("permission.accessibility"),
                    CopyReason::NoPermission => Some("permission.post_event"),
                    CopyReason::PasteOff => Some("policy.paste_off"),
                    CopyReason::CopyOnly => Some("policy.copy_only"),
                    CopyReason::Terminal => Some("policy.terminal"),
                    CopyReason::RemoteDesktop => Some("policy.remote_desktop"),
                    CopyReason::VirtualMachine => Some("policy.virtual_machine"),
                    CopyReason::NonstandardShortcut => Some("policy.nonstandard_shortcut"),
                    CopyReason::NoTarget => Some("policy.no_target"),
                    CopyReason::SecureInput => Some("secure_input"),
                    CopyReason::SelectionNotShown | CopyReason::CitationNotSelected => Some("selection"),
                    CopyReason::ClipboardChanged => Some("clipboard"),
                    _ => None, // Keep the detailed AX/readiness/lifecycle failure stage.
                };
                if let Some(stage) = stage {
                    self.trace.stage(stage);
                }
            }
        }
        self.trace.finish(safety::elapsed().saturating_sub(self.started));
    }

    /// AppKit state and layouts are read on the main thread; the paste waits
    /// off it, never longer than a check step allows.
    fn on_main<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        self.on_main_for(ASK_LIMIT, work)
    }

    fn on_main_for<T: Send + 'static>(&self, limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (sender, receiver) = mpsc::channel();
        let trace = self.trace.clone();
        if !self.host.run_on_main(move || {
            let _ = sender.send(trace.with(work));
        }) {
            return None;
        }
        receiver.recv_timeout(limit).ok()
    }
}

impl<H: Host> Desk for Mac<H> {
    type Window = super::HostWindow;

    fn delivery_began(&self) -> Instant {
        self.began
    }

    fn stamp(&self) -> super::SafetyStamp {
        // A failed pre-write sample is immutable evidence. Do not overwrite its
        // diagnostic with a later good sample while checking the same refusal.
        if self.stamp_unavailable {
            return safety::stamp();
        }
        self.trace.with(|| {
            diagnostics::stage("lifecycle");
            safety::stamp()
        })
    }

    fn app_choice(&self, captured: &super::Captured) -> Result<Option<ibis_core::destination::AppPaste>, CopyReason> {
        let Some(id) = &captured.target.app else {
            return captured.paste;
        };
        self.host
            .current_paste(id, captured.app_identity.as_deref())
            .unwrap_or(captured.paste)
    }

    fn may_post(&self) -> bool {
        CGPreflightPostEventAccess()
    }

    fn ask_to_post(&self) {
        if !ASKED.swap(true, Ordering::SeqCst) {
            self.host.open_paste_guide();
        }
    }

    fn stage(&self, stage: &'static str) {
        self.trace.stage(stage);
    }

    fn settle(&self) {}

    fn frontmost(&self) -> Result<Option<Front>, CopyReason> {
        // The shared app query is activation only. macOS ready() additionally
        // proves the original document/surface; finish() repeats the full guards.
        self.on_main(active_app).ok_or(CopyReason::PasteUnavailable)
    }

    fn ready(&self, request: &DeliveryRequest, proof: &DeliveryTicket) -> Result<bool, CopyReason> {
        let request = PostRequest::new(
            DeliveryRequest {
                pid: request.pid,
                id: request.id.clone(),
                began: request.began,
                deadline: request.deadline,
            },
            proof,
        )
        .queued(Instant::now());
        let limit = ASK_LIMIT.min(request.deadline.saturating_duration_since(Instant::now()));
        let host = self.host.clone();
        self.on_main_for(limit, move || {
            if Instant::now() >= request.deadline {
                return Err(CopyReason::PasteUnavailable);
            }
            let owns = || host.last_target().owns(&request);
            let hidden = || host.picker_hidden();
            if !owns() {
                return Err(CopyReason::TargetChanged);
            }
            if !hidden() {
                return Ok(false);
            }
            request
                .stamp
                .check(safety::stamp())
                .map_err(|failure| failure.reason())?;
            let Some(front) = active_app() else { return Ok(false) };
            let matches = front.pid == request.pid && front.id.as_deref() == Some(&request.id);
            diagnostics::owner(matches);
            if !matches {
                return Ok(false);
            }
            let probe = safety::PostProbe::new().map_err(|failure| failure.reason())?;
            let current = focus::current(
                request.pid,
                request.window,
                request.deadline,
                || probe.before_focus().map_err(|failure| failure.reason()),
                || {
                    request
                        .stamp
                        .check(probe.finish().map_err(|failure| failure.reason())?)
                        .map_err(|failure| failure.reason())
                },
            );
            if !owns() {
                return Err(CopyReason::TargetChanged);
            }
            if !hidden() {
                return Ok(false);
            }
            // Only a focus mismatch is pending. AX failures retain their reason;
            // a replaced document/sheet is never captured or adopted here.
            match current {
                Ok(token) => Ok(token.is_some() && token == request.window),
                Err(CopyReason::TargetChanged) => Ok(false),
                Err(reason) => Err(reason),
            }
        })
        .ok_or(CopyReason::PasteUnavailable)?
    }

    fn finish(&self, request: DeliveryRequest, proof: &DeliveryTicket) -> PostResult {
        // This deadline belongs to the queued task too, not just its caller.
        let request = PostRequest::new(request, proof).queued(Instant::now());
        let limit = request.deadline.saturating_duration_since(Instant::now());
        let pending = Arc::new(PendingPost::default());
        let queued = Arc::clone(&pending);
        let host = self.host.clone();
        self.on_main_for(limit, move || {
            let Some(main) = MainThreadMarker::new() else {
                return PostResult::Unavailable;
            };
            if Instant::now() >= request.deadline {
                return PostResult::Unavailable;
            }
            // Resolve the layout and create the events before the final
            // guards. No separate main-thread wait may follow the flag.
            let Some(key) = host.paste_key() else {
                return PostResult::Refused;
            };
            let source = CGEventSource::new(CGEventSourceStateID::Private);
            let events = [true, false].map(|down| CGEvent::new_keyboard_event(source.as_deref(), key, down));
            let [Some(down), Some(up)] = events else {
                return PostResult::Refused;
            };
            for event in [&down, &up] {
                CGEvent::set_flags(Some(event), CGEventFlags::MaskCommand);
            }
            let probe = match safety::PostProbe::new() {
                Ok(probe) => probe,
                Err(failure) => return failure.result(),
            };
            queued.run(|| {
                host.last_target().post_if_current(&request, || {
                    checked_post(
                        &Ready {
                            _main: main,
                            host: &host,
                            down: &down,
                            up: &up,
                            request: &request,
                            probe,
                        },
                        &request,
                    )
                })
            })
        })
        .unwrap_or_else(|| pending.cancel())
    }

    fn wait(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Constructed and used only inside the final main-thread task.
struct Ready<'a, H> {
    _main: MainThreadMarker,
    host: &'a H,
    down: &'a CGEvent,
    up: &'a CGEvent,
    request: &'a PostRequest,
    probe: safety::PostProbe,
}

impl<H: Host> PostDesk for Ready<'_, H> {
    fn post_event_granted(&self) -> bool {
        diagnostics::stage("permission.post_event");
        CGPreflightPostEventAccess()
    }
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn stamp(&self) -> super::SafetyStamp {
        diagnostics::stage("lifecycle");
        super::SafetyStamp::now()
    }

    fn current(&self, _presentation: u64) -> bool {
        diagnostics::stage("presentation");
        // The caller holds LastTarget's ownership lock through checked_post.
        // Ready requires the main-thread marker: the host answers this query
        // inline on that thread, never dispatching or waiting on it.
        self.host.picker_hidden()
    }

    fn frontmost(&self, refresh: impl FnOnce() -> Result<(), CopyReason>) -> Result<Option<Front>, CopyReason> {
        let Some(mut front) = active_app() else {
            diagnostics::owner(false);
            return Ok(None);
        };
        let matches = front.pid == self.request.pid && front.id.as_deref() == Some(&self.request.id);
        diagnostics::owner(matches);
        if !matches {
            return Err(CopyReason::TargetChanged);
        }
        front.window = focus::current(
            front.pid,
            self.request.window,
            self.request.deadline,
            || {
                self.probe.before_focus().map_err(|failure| failure.reason())?;
                refresh()
            },
            || {
                // A sleep/lock during AX must not escape expiry. This completion
                // guard uses no mutex; identity comparison immediately follows it.
                let stamp = self.probe.finish().map_err(|failure| failure.reason())?;
                self.request.stamp.check(stamp).map_err(|failure| failure.reason())?;
                if Instant::now() >= self.request.deadline {
                    return Err(CopyReason::PasteUnavailable);
                }
                Ok(())
            },
        )?;
        Ok(Some(front))
    }

    fn selection_unchanged(&self, selection: &Selection) -> Result<(), CopyReason> {
        diagnostics::stage("selection");
        focus::selection_unchanged(self.request.pid, selection, self.request.deadline)
    }

    fn refused(&self, reason: CopyReason) -> CopyReason {
        focus::refused(self.request.pid, reason)
    }

    fn change_count(&self) -> Option<i64> {
        diagnostics::stage("clipboard");
        i64::try_from(NSPasteboard::generalPasteboard().changeCount()).ok()
    }

    fn secure_input(&self) -> Option<bool> {
        diagnostics::stage("secure_input");
        secure_input::enabled()
    }

    fn seconds_since_input(&self, event: InputPress) -> f64 {
        let event = match event {
            InputPress::Key => CGEventType::KeyDown,
            InputPress::LeftMouse => CGEventType::LeftMouseDown,
            InputPress::RightMouse => CGEventType::RightMouseDown,
            InputPress::OtherMouse => CGEventType::OtherMouseDown,
        };
        CGEventSource::seconds_since_last_event_type(CGEventSourceStateID::CombinedSessionState, event)
    }

    fn input_unchanged(&self, began: Instant) -> Result<(), PostResult> {
        diagnostics::stage("input");
        check_input_since(self, began)?;
        // Native input sampling also takes time. Finish with the owned clock
        // correlation/epoch, with no mutex, notification IPC or UI dispatch.
        let stamp = self.probe.finish().map_err(|failure| failure.result())?;
        self.request.stamp.check(stamp).map_err(|failure| failure.result())
    }

    fn post(&self, pid: i32) -> bool {
        if !self.host.delivery_active() || Instant::now() >= self.request.deadline {
            return false;
        }
        for event in [self.down, self.up] {
            CGEvent::post_to_pid(pid, Some(event));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::destination::System;
    use std::cell::Cell;

    #[test]
    fn repeated_show_while_the_ibis_panel_is_key_preserves_the_external_capture_and_identity_bank() {
        let external = Front {
            app_identity: None,
            id: Some("com.microsoft.word".into()),
            pid: 42,
            window: Some(100),
            focus_failure: None,
            name: Some("Writer".into()),
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        };
        let bank_kept = Cell::new(true);
        // NSWorkspace still names Word; the key NSPanel belongs to Ibis.
        let front = capture_front(Some(external), 7, true, |_| {
            bank_kept.set(false);
            Err(CopyReason::PasteUnavailable)
        });
        assert_eq!(
            super::super::capture::captured(System::Macos, front, 7),
            None,
            "an own key window must keep LastTarget's prior app/window"
        );
        assert!(bank_kept.get(), "a repeated show must not clear the AX identity bank");
    }

    #[test]
    fn a_failed_capture_cannot_claim_an_unproven_target_changed() {
        let active = || Front {
            app_identity: None,
            id: Some("com.microsoft.word".into()),
            pid: 42,
            window: None,
            focus_failure: None,
            name: Some("Writer".into()),
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        };
        let front = capture_front(Some(active()), 7, false, |_| Err(CopyReason::TargetChanged));
        let captured = super::super::capture::captured(System::Macos, front, 7).unwrap_or_else(|| panic!("capture"));
        assert_eq!(captured.window, None);
        assert_eq!(captured.focus_failure, Some(CopyReason::PasteUnavailable));
        // A field that hides typing, or secure typing, keeps its own words.
        for reason in [CopyReason::SecureField, CopyReason::SecureInput] {
            let front = capture_front(Some(active()), 7, false, |_| Err(reason));
            let captured =
                super::super::capture::captured(System::Macos, front, 7).unwrap_or_else(|| panic!("capture"));
            assert_eq!(captured.focus_failure, Some(reason));
        }
    }

    #[test]
    fn manual_accessibility_runs_by_default_only_for_apps_allowed_to_paste() {
        use ibis_core::destination::{AppId, AppPaste, System};
        let front = Front {
            app_identity: None,
            id: None,
            pid: 42,
            window: None,
            focus_failure: None,
            name: None,
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        };
        for id in [
            "com.apple.terminal",
            "com.microsoft.rdc.macos",
            "com.parallels.desktop.console",
        ] {
            assert!(!manual_accessibility_policy(
                &front,
                AppId {
                    system: System::Macos,
                    id: id.into()
                },
                Some(AppPaste::Paste),
                true
            ));
        }
        let chrome = || AppId {
            system: System::Macos,
            id: "com.google.chrome".into(),
        };
        assert!(manual_accessibility_policy(
            &front,
            AppId {
                system: System::Macos,
                id: "com.anthropic.claudefordesktop".into()
            },
            None,
            true
        ));
        let unknown = || AppId {
            system: System::Macos,
            id: "org.example.unknown".into(),
        };
        assert!(manual_accessibility_policy(
            &front,
            unknown(),
            Some(AppPaste::Paste),
            true
        ));
        assert!(manual_accessibility_policy(&front, unknown(), None, true));
        assert!(!manual_accessibility_policy(
            &front,
            unknown(),
            Some(AppPaste::CopyOnly),
            true
        ));
        assert!(manual_accessibility_policy(&front, chrome(), None, true));
        assert!(!manual_accessibility_policy(
            &front,
            chrome(),
            Some(AppPaste::CopyOnly),
            true
        ));
        assert!(!manual_accessibility_policy(&front, chrome(), None, false));
    }
}
