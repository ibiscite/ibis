use std::time::{Duration, Instant};

use ibis_core::destination::{CopyReason, Decision, PastePermission};

use super::capture::Front;
use super::destination::delivery_decision;
use super::{
    Captured, Delivered, DeliveryTicket, LATE, PostResult, RETURN_CHECKS, RETURN_LIMIT, RETURN_STEP, SETTLE, SYSTEM,
    SafetyStamp,
};

/// The system calls a paste needs, so the decision is testable without them.
pub(super) trait Desk {
    /// The window a ticket returns to on this system.
    type Window;
    /// One immutable start covers policy work, readiness and the queued post.
    #[cfg(any(target_os = "macos", test))]
    fn delivery_began(&self) -> Instant {
        Instant::now()
    }
    /// Release keys left by an earlier partial Windows injection, including
    /// on deliveries that will only copy. macOS has no pending releases.
    fn release_keys(&self) -> bool {
        true
    }
    fn stamp(&self) -> SafetyStamp {
        SafetyStamp::now()
    }
    /// The one clock delivery measures its limits on: readiness and the
    /// copy's age. A fake advances it instead of sleeping.
    fn delivery_clock(&self) -> Instant {
        Instant::now()
    }
    /// Ibis may post key events (macOS PostEvent, independent of AX trust;
    /// Windows requires no permission).
    fn may_post(&self) -> bool;
    /// Show where to give that permission; at most once per run.
    fn ask_to_post(&self);
    fn stage(&self, _stage: &'static str) {}
    /// Windows retains its existing restoration settle. macOS waits for the
    /// captured document/surface instead, without an unconditional sleep.
    fn settle(&self) {
        self.wait(SETTLE);
    }
    /// The person's paste choice for the captured app as saved now, reread
    /// just before the final post. A system that keeps no per-app choices
    /// returns the one frozen with the copy.
    fn app_choice(&self, captured: &Captured) -> Result<bool, CopyReason> {
        captured.paste
    }
    /// Restore only a proven target before waiting for it to come forward.
    fn prepare(&self) -> Result<(), CopyReason> {
        Ok(())
    }
    /// The app in front, or `None` once the picker has been shown again.
    /// A failed proof must keep its reason while waiting for that app.
    fn frontmost(&self) -> Result<Option<Front>, CopyReason>;
    fn ready(&self, request: &DeliveryRequest, _proof: &DeliveryTicket<Self::Window>) -> Result<bool, CopyReason> {
        Ok(self
            .frontmost()?
            .is_some_and(|front| front.pid == request.pid && front.id.as_deref() == Some(&request.id)))
    }
    /// Finish with this platform's proof and final guards. On macOS all
    /// checks and posting run together in one main-thread task.
    fn finish(&self, request: DeliveryRequest, proof: &DeliveryTicket<Self::Window>) -> PostResult;
    fn wait(&self, time: Duration);
}

#[cfg_attr(not(any(target_os = "macos", target_os = "windows", test)), allow(dead_code))]
pub(super) struct DeliveryRequest {
    pub(super) pid: i32,
    pub(super) id: String,
    #[cfg(any(target_os = "macos", test))]
    pub(super) began: Instant,
    pub(super) deadline: Instant,
}

/// Paste a proven copy into its captured app, or say why it stays copied.
/// `consent` reads the paste setting from its owner: when delivery decides,
/// and again just before the final post, off every lock, so Paste turned off
/// while the app came back still only copies. `None`, a setting that cannot
/// be read, only copies too.
pub(super) fn deliver<D: Desk>(
    desk: &D,
    proof: Option<&DeliveryTicket<D::Window>>,
    consent: impl Fn() -> Option<bool>,
) -> Delivered {
    #[cfg(any(target_os = "macos", test))]
    let began = desk.delivery_began();
    if !desk.release_keys() {
        return key_release_failed();
    }
    let Some(enabled) = consent() else {
        return Delivered::copied(CopyReason::PasteUnavailable);
    };
    let unknown = Captured::unknown(SYSTEM);
    let captured = proof.and_then(DeliveryTicket::captured).unwrap_or(&unknown);
    let permission = PastePermission {
        enabled,
        granted: enabled && desk.may_post(),
        copy_only: captured.paste.unwrap_or(false),
    };
    let copied = Delivered::copied;
    if proof.is_some_and(|proof| !proof.policy_current()) {
        return copied(CopyReason::PasteUnavailable);
    }
    match delivery_decision(captured, permission) {
        Decision::Copy(reason @ (CopyReason::NoPermission | CopyReason::AccessibilityRequired)) => {
            desk.ask_to_post();
            copied(reason)
        }
        Decision::Copy(reason) => copied(reason),
        Decision::Paste => {
            let Some(proof) = proof else {
                return copied(CopyReason::NoTarget);
            };
            let deadline = proof.written + LATE;
            if let Err(failure) = proof.check_age(desk.stamp(), desk.delivery_clock()) {
                return copied(failure.reason());
            }
            if let Err(reason) = desk.prepare() {
                return copied(reason);
            }
            let Some(pid) = captured.pid else {
                return copied(CopyReason::NoTarget);
            };
            // The same process and app: a process number alone can be reused.
            let id = captured.target.app.as_ref().map(|app| app.id.as_str());
            let started = desk.delivery_clock();
            let request = DeliveryRequest {
                pid,
                id: id.unwrap_or_default().to_owned(),
                #[cfg(any(target_os = "macos", test))]
                began,
                deadline: deadline.min(started + RETURN_LIMIT),
            };
            let mut checks = 0;
            // A timed-out Accessibility read says nothing about the target (an
            // app busy taking focus back, or handling a keystroke): every check
            // runs again, fresh, while the return time lasts. Nothing is relaxed,
            // and a final check that timed out posted nothing and never will.
            let mut waiting_for;
            let result = loop {
                if let Err(failure) = proof.check_age(desk.stamp(), desk.delivery_clock()) {
                    return copied(failure.reason());
                }
                desk.stage("readiness");
                let ready = match desk.ready(&request, proof) {
                    Ok(ready) => {
                        waiting_for = CopyReason::TargetChanged;
                        ready
                    }
                    Err(CopyReason::PasteUnavailable) => {
                        waiting_for = CopyReason::PasteUnavailable;
                        false
                    }
                    Err(reason) => return copied(reason),
                };
                if let Err(failure) = proof.check_age(desk.stamp(), desk.delivery_clock()) {
                    return copied(failure.reason());
                }
                // A check that proved the target ready counts even when a busy
                // system made it finish after the limit; the final guards and
                // the paste's own deadline still decide.
                if ready {
                    desk.settle();
                    match consent() {
                        Some(true) => {}
                        Some(false) => return copied(CopyReason::PasteOff),
                        None => return copied(CopyReason::PasteUnavailable),
                    }
                    // The app's choice may have changed, or become unreadable,
                    // in another process while the target came back.
                    match desk.app_choice(captured) {
                        Ok(false) => {}
                        Ok(true) => return copied(CopyReason::CopyOnly),
                        Err(reason) => return copied(reason),
                    }
                    desk.stage("post.queue");
                    let result = desk.finish(
                        DeliveryRequest {
                            pid,
                            id: id.unwrap_or_default().to_owned(),
                            #[cfg(any(target_os = "macos", test))]
                            began,
                            deadline,
                        },
                        proof,
                    );
                    if result != PostResult::Unavailable {
                        break result;
                    }
                    waiting_for = CopyReason::PasteUnavailable;
                }
                // Only a target that is not back, or not answering, in time stays copied.
                if desk.delivery_clock().duration_since(started) >= RETURN_LIMIT || checks >= RETURN_CHECKS {
                    desk.stage("readiness.timeout");
                    return copied(waiting_for);
                }
                desk.wait(RETURN_STEP);
                checks += 1;
            };
            match result {
                PostResult::Pasted => Delivered::Pasted {
                    app: captured.name.clone(),
                },
                PostResult::SecureInput => copied(CopyReason::SecureInput),
                PostResult::Unavailable => copied(CopyReason::PasteUnavailable),
                PostResult::Expired => copied(CopyReason::PasteExpired),
                PostResult::TargetChanged => copied(CopyReason::TargetChanged),
                PostResult::SelectionNotShown => copied(CopyReason::SelectionNotShown),
                PostResult::CitationNotSelected => copied(CopyReason::CitationNotSelected),
                PostResult::ClipboardChanged => copied(CopyReason::ClipboardChanged),
                PostResult::AccessibilityRequired => {
                    desk.ask_to_post();
                    copied(CopyReason::AccessibilityRequired)
                }
                PostResult::NoPermission => {
                    desk.ask_to_post();
                    copied(CopyReason::NoPermission)
                }
                PostResult::SecureField => copied(CopyReason::SecureField),
                #[cfg(any(target_os = "windows", test))]
                PostResult::KeyReleaseFailed => key_release_failed(),
                #[cfg(any(target_os = "windows", test))]
                PostResult::PartialInput => Delivered::Unknown {
                    reason: super::DeliveryFailure::PartialInput,
                },
                PostResult::Refused => copied(CopyReason::PasteUnavailable),
            }
        }
    }
}

pub fn key_release_failed() -> Delivered {
    Delivered::Unknown {
        reason: super::DeliveryFailure::KeyReleaseFailed,
    }
}
