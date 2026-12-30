use std::time::{Duration, Instant};

use ibis_core::destination::CopyReason;

use super::capture::Front;
use super::{Delivered, DeliveryRequest, DeliveryTicket, Desk, PostResult, SafetyFailure, SafetyStamp, deliver};

// One synchronous native paste per thread. Record the failing probe, never
// sample the window or clipboard again to explain a refusal.
#[cfg(debug_assertions)]
pub(super) mod diagnosis {
    use std::cell::Cell;

    thread_local! {
        static PROBE: Cell<(&'static str, &'static str)> = const { Cell::new(("prepare", "capture")) };
    }

    pub fn stage(name: &'static str) {
        // A timeout explains the last unsuccessful poll. A fresh poll starts
        // with the app comparison unless a more specific probe fails.
        let guard = match name {
            "readiness.timeout" => PROBE.get().1,
            "prepare" => "capture",
            _ => "app",
        };
        PROBE.set((name, guard));
    }

    pub fn guard(name: &'static str) {
        PROBE.set((PROBE.get().0, name));
    }

    #[cfg(windows)]
    pub fn last() -> (&'static str, &'static str) {
        PROBE.get()
    }
}

/// Keyboard focus belongs to the captured window and travels with its ticket.
/// Several UI Automation elements can share one native control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    pub active: usize,
    pub control: Option<std::num::NonZeroUsize>,
    /// Optional at capture. Once observed, it must be proved again.
    pub runtime: Option<Vec<i32>>,
    pub selection: Option<(i32, i32)>,
}

pub struct Field {
    pub password: bool,
    pub runtime: Option<Vec<i32>>,
    pub selection: Option<(i32, i32)>,
}

/// Windows checks that can be exercised with fake HWNDs on every host.
pub trait TicketDesk {
    type Window;
    fn stamp(&self) -> SafetyStamp {
        SafetyStamp::now()
    }
    fn release_keys(&self) -> bool;
    fn keys_unreleased(&self) -> bool;
    fn frontmost(&self) -> Option<Front>;
    /// The last check found a key still held or the clipboard open in another
    /// app. Both pass by themselves, so the paste waits.
    fn held_back(&self) -> bool;
    /// The person clicked or typed since the picker hid, so the caret may be
    /// elsewhere in the same field.
    fn person_acted(&self) -> bool;
    /// UI Automation checks the focused field in the target process. Failure
    /// or timeout is unproven, not evidence of a password field.
    fn focused_field(&self, pid: i32, check_runtime: bool) -> Option<Field>;
    fn captured_focus(window: &Self::Window) -> &Focus;
    /// Native input queue only, also sampled under the injection locks.
    fn focused_control(&self, window: usize) -> Option<std::num::NonZeroUsize>;
    fn wait(&self, time: Duration);
    fn generation(&self) -> u64;
    /// Also called under destination and injection locks. Must use native
    /// state, with no dispatch to or wait on the UI thread.
    fn picker_hidden(&self) -> bool;
    fn restore(&self, window: &Self::Window, pid: i32) -> bool;
    fn window_in_front(&self, window: &Self::Window) -> bool;
    fn check_clipboard(&self, ticket: i64) -> Result<(), CopyReason>;
    /// Check the ticket after any injection lock/recovery wait, immediately
    /// before sending fresh key-downs. Releasing old keys needs no ticket.
    /// `last` runs after every other check and probe, as the very last step:
    /// the ticket's own clipboard sequence, window and focus, nothing that waits.
    fn post_if(&self, pid: i32, ready: impl Fn() -> bool, last: impl Fn() -> bool) -> bool;
    /// The saved per-app choice, read again just before the paste posts.
    fn app_choice(&self, captured: &super::Captured) -> Result<Option<ibis_core::destination::AppPaste>, CopyReason> {
        captured.paste
    }
}

struct TicketDeskGuard<'a, D: TicketDesk> {
    desk: &'a D,
    ticket: &'a DeliveryTicket<D::Window>,
}

impl<D: TicketDesk> TicketDeskGuard<'_, D> {
    fn current(&self) -> Result<(), CopyReason> {
        if !self.ticket.policy.current() {
            return Err(CopyReason::PasteUnavailable);
        }
        // A stale presentation is distinct from replaced or unreadable clipboard evidence.
        if self.desk.generation() != self.ticket.target.presentation.wrapping_add(1) {
            #[cfg(debug_assertions)]
            diagnosis::guard("generation");
            return Err(CopyReason::TargetChanged);
        }
        if !self.desk.picker_hidden() {
            #[cfg(debug_assertions)]
            diagnosis::guard("picker");
            return Err(CopyReason::TargetChanged);
        }
        if self.desk.person_acted() {
            #[cfg(debug_assertions)]
            diagnosis::guard("input");
            return Err(CopyReason::TargetChanged);
        }
        self.desk.check_clipboard(self.ticket.clipboard)
    }

    /// While the window comes back its child may not have focus yet. Only
    /// readiness can wait for that. A different control ends this attempt.
    fn focus_ready(&self) -> Result<bool, CopyReason> {
        let window = self.ticket.target.window.as_ref().ok_or(CopyReason::TargetChanged)?;
        if !self.desk.window_in_front(window) {
            #[cfg(debug_assertions)]
            diagnosis::guard("window");
            return Ok(false);
        }
        let focus = D::captured_focus(window);
        let result = match (focus.control, self.desk.focused_control(focus.active)) {
            (Some(expected), Some(current)) if expected == current => return Ok(true),
            // Activation can briefly focus the frame before it restores the
            // editor. Only readiness waits. The injection guard requires true.
            (Some(_), Some(current)) if current.get() == focus.active => Ok(false),
            (Some(_), None) => Ok(false),
            _ => Err(CopyReason::TargetChanged),
        };
        #[cfg(debug_assertions)]
        diagnosis::guard("focus");
        result
    }

    fn target_in_front(&self, request: &DeliveryRequest) -> Result<(), CopyReason> {
        self.current()?;
        let front = self.desk.frontmost();
        if front.is_none() && self.desk.held_back() {
            return Err(CopyReason::PasteUnavailable);
        }
        let back = front.is_some_and(|front| front.pid == request.pid && front.id.as_deref() == Some(&request.id))
            && self.focus_ready() == Ok(true);
        // The front-app and clipboard probes can wait, and a clipboard manager
        // can replace the citation meanwhile: the clipboard is checked last.
        self.current()?;
        if back { Ok(()) } else { Err(CopyReason::TargetChanged) }
    }

    fn checked(&self, request: &DeliveryRequest) -> Result<(), PostResult> {
        self.ticket
            .check_age(self.desk.stamp(), Instant::now())
            .map_err(SafetyFailure::result)?;
        if Instant::now() >= request.deadline {
            return Err(PostResult::Copied(CopyReason::PasteExpired));
        }
        self.target_in_front(request).map_err(|reason| match reason {
            CopyReason::TargetChanged | CopyReason::ClipboardChanged => PostResult::Copied(reason),
            _ => PostResult::Unavailable,
        })?;
        // Windows target/provider queries can wait. Recheck the immutable
        // pre-I/O deadline after them; SendInput has its own final native guard.
        self.ticket
            .check_age(self.desk.stamp(), Instant::now())
            .map_err(SafetyFailure::result)?;
        if Instant::now() >= request.deadline {
            return Err(PostResult::Copied(CopyReason::PasteExpired));
        }
        Ok(())
    }
}

impl<D: TicketDesk> Desk for TicketDeskGuard<'_, D> {
    type Window = D::Window;

    #[cfg(debug_assertions)]
    fn stage(&self, name: &'static str) {
        diagnosis::stage(name);
    }

    fn stamp(&self) -> SafetyStamp {
        self.desk.stamp()
    }
    fn release_keys(&self) -> bool {
        self.desk.release_keys()
    }
    fn may_post(&self) -> bool {
        true
    }
    fn app_choice(&self, captured: &super::Captured) -> Result<Option<ibis_core::destination::AppPaste>, CopyReason> {
        self.desk.app_choice(captured)
    }
    fn prepare(&self) -> Result<(), CopyReason> {
        #[cfg(debug_assertions)]
        diagnosis::stage("prepare");
        self.current()?;
        if self
            .ticket
            .target
            .window
            .as_ref()
            .zip(self.ticket.target.captured.as_ref().and_then(|c| c.pid))
            .is_some_and(|(window, pid)| self.desk.restore(window, pid))
        {
            Ok(())
        } else {
            Err(CopyReason::TargetChanged)
        }
    }

    fn frontmost(&self) -> Result<Option<Front>, CopyReason> {
        self.current()?;
        Ok(self.focus_ready()?.then(|| self.desk.frontmost()).flatten())
    }

    fn finish(&self, request: DeliveryRequest, _: &DeliveryTicket<D::Window>) -> PostResult {
        if let Err(result) = self.checked(&request) {
            return result;
        }
        let Some(focus) = self.ticket.target.window.as_ref().map(D::captured_focus) else {
            return PostResult::Copied(CopyReason::TargetChanged);
        };
        let field = self
            .desk
            .focused_field(request.pid, focus.runtime.is_some() || focus.selection.is_some());
        if let Err(result) = self.checked(&request) {
            return result;
        }
        let Some(field) = field else {
            return PostResult::Refused;
        };
        if field.password {
            return PostResult::Copied(CopyReason::SecureField);
        }
        if focus.runtime.is_some() && field.runtime != focus.runtime
            || focus.selection.is_some() && field.selection != focus.selection
        {
            #[cfg(debug_assertions)]
            diagnosis::guard("focus");
            return PostResult::Copied(CopyReason::TargetChanged);
        }
        // Remember the failure that actually prevented injection, rather than
        // re-querying mutable evidence and inventing a different refusal reason.
        let refused = std::cell::Cell::new(None);
        let last = || {
            let result = match self.desk.check_clipboard(self.ticket.clipboard) {
                Err(CopyReason::PasteUnavailable) => Some(PostResult::Unavailable),
                Err(_) => Some(PostResult::Copied(CopyReason::ClipboardChanged)),
                Ok(())
                    if self.focus_ready() != Ok(true)
                        || self.desk.person_acted()
                        || self.desk.generation() != self.ticket.target.presentation.wrapping_add(1)
                        || !self.desk.picker_hidden() =>
                {
                    Some(PostResult::Copied(CopyReason::TargetChanged))
                }
                Ok(()) if Instant::now() >= request.deadline => Some(PostResult::Copied(CopyReason::PasteExpired)),
                Ok(()) => None,
            };
            refused.set(result.or(refused.get()));
            result.is_none()
        };
        if self.desk.post_if(
            request.pid,
            || match self.checked(&request) {
                Ok(()) => true,
                Err(result) => {
                    refused.set(Some(result));
                    false
                }
            },
            last,
        ) {
            PostResult::Pasted
        } else if self.desk.keys_unreleased() {
            PostResult::KeyReleaseFailed
        } else {
            // Nothing was sent, so what only passes by can be waited for again.
            refused.get().unwrap_or(if self.desk.held_back() {
                PostResult::Unavailable
            } else {
                PostResult::Refused
            })
        }
    }

    fn wait(&self, time: Duration) {
        self.desk.wait(time);
    }
}

pub fn deliver_ticket<D: TicketDesk>(
    desk: &D,
    ticket: &DeliveryTicket<D::Window>,
    consent: impl Fn() -> Option<bool>,
) -> Delivered {
    deliver(&TicketDeskGuard { desk, ticket }, Some(ticket), consent)
}
