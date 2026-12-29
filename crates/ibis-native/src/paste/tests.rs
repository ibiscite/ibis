use super::*;
use ibis_core::destination::{AppId, Target};
use std::cell::{Cell, RefCell};

const COUNT: i64 = 11;
const PRESENTATION: u64 = 8;

struct Fake {
    app_id: &'static str,
    may_post: bool,
    post_event_granted: Cell<bool>,
    fronts: RefCell<Vec<i32>>,
    returning_windows: RefCell<Vec<Option<u32>>>,
    after_return_wait: Option<fn(&Fake)>,
    input_on_first_wait: Cell<Option<fn(&Fake)>>,
    waits: Cell<u32>,
    clock: Cell<Instant>,
    stamp: Cell<SafetyStamp>,
    window: Cell<Option<u32>>,
    focus_error: Cell<Option<CopyReason>>,
    /// Accessibility reads that time out before the app answers again, as an
    /// app busy taking focus back or handling a keystroke does.
    busy_returning: Cell<u32>,
    busy_final: Cell<u32>,
    presentation: Cell<u64>,
    hidden: bool,
    change_count: Cell<i64>,
    secure: Cell<Option<bool>>,
    /// The target's focused control hides what is typed, as a password field.
    hides_typing: bool,
    query_delay: Duration,
    queue_delay: Duration,
    /// How long a readiness check takes, as on a heavily loaded system.
    ready_stall: Duration,
    secure_after_queue: Option<bool>,
    front_after_queue: Option<i32>,
    replace_during_check: bool,
    after_check: Option<fn(&Fake)>,
    after_window_query: Option<fn(&Fake)>,
    in_final_query: Cell<bool>,
    replace_on_refresh_stamp: bool,
    focus_after_final_check: bool,
    posted_windows: RefCell<Vec<Option<u32>>>,
    document: Cell<u32>,
    posted_documents: RefCell<Vec<u32>>,
    input_events: Cell<[Option<Instant>; 4]>,
    input_error: Option<f64>,
    checks: RefCell<Vec<&'static str>>,
    posts: RefCell<Vec<i32>>,
    /// What the final selection read finds, or why it fails.
    selection_now: RefCell<Option<Result<Selection, CopyReason>>>,
    /// The app's saved choice when the final check rereads it; `None` keeps the frozen one.
    choice_now: Cell<Option<Result<Option<AppPaste>, CopyReason>>>,
}

impl Fake {
    fn new() -> Self {
        Self {
            app_id: "com.microsoft.word",
            may_post: true,
            post_event_granted: Cell::new(true),
            fronts: RefCell::new(vec![42]),
            returning_windows: RefCell::new(Vec::new()),
            after_return_wait: None,
            input_on_first_wait: Cell::new(None),
            waits: Cell::new(0),
            clock: Cell::new(Instant::now()),
            stamp: Cell::new(SafetyStamp {
                epoch: 1,
                elapsed: Duration::ZERO,
            }),
            window: Cell::new(Some(100)),
            focus_error: Cell::new(None),
            busy_returning: Cell::new(0),
            busy_final: Cell::new(0),
            presentation: Cell::new(PRESENTATION),
            hidden: true,
            change_count: Cell::new(COUNT),
            secure: Cell::new(Some(false)),
            hides_typing: false,
            query_delay: Duration::ZERO,
            queue_delay: Duration::ZERO,
            ready_stall: Duration::ZERO,
            secure_after_queue: None,
            front_after_queue: None,
            replace_during_check: false,
            after_check: None,
            after_window_query: None,
            in_final_query: Cell::new(false),
            replace_on_refresh_stamp: false,
            focus_after_final_check: false,
            posted_windows: RefCell::default(),
            document: Cell::new(1),
            posted_documents: RefCell::default(),
            input_events: Cell::new([None; 4]),
            input_error: None,
            checks: RefCell::default(),
            posts: RefCell::default(),
            selection_now: RefCell::new(None),
            choice_now: Cell::new(None),
        }
    }

    fn front(&self) -> Option<Front> {
        self.fronts.borrow().first().map(|&pid| Front {
            id: Some(self.app_id.into()),
            pid,
            window: self.window.get(),
            ..Front::default()
        })
    }
}

impl Desk for Fake {
    type Window = HostWindow;

    fn delivery_began(&self) -> Instant {
        self.clock.get()
    }

    fn delivery_clock(&self) -> Instant {
        self.clock.get()
    }

    fn stamp(&self) -> SafetyStamp {
        self.stamp.get()
    }

    fn may_post(&self) -> bool {
        self.may_post
    }
    fn frontmost(&self) -> Result<Option<Front>, CopyReason> {
        if self.busy_returning.get() > 0 {
            self.busy_returning.set(self.busy_returning.get() - 1);
            return Err(CopyReason::PasteUnavailable);
        }
        if let Some(window) = self.returning_windows.borrow().first() {
            self.window.set(*window);
        }
        Ok(self.front())
    }
    fn settle(&self) {}
    fn app_choice(&self, captured: &Captured) -> Result<Option<AppPaste>, CopyReason> {
        self.choice_now.get().unwrap_or(captured.paste)
    }
    fn ready(&self, request: &DeliveryRequest, proof: &DeliveryTicket) -> Result<bool, CopyReason> {
        self.clock.set(self.clock.get() + self.ready_stall);
        let front = Desk::frontmost(self)?;
        Ok(front.is_some_and(|front| {
            front.pid == request.pid
                && front.id.as_deref() == Some(&request.id)
                && front.window.is_some()
                && front.window == proof.captured().and_then(|captured| captured.window)
        }))
    }
    fn finish(&self, request: DeliveryRequest, proof: &DeliveryTicket) -> PostResult {
        let request = PostRequest::new(request, proof).queued(self.clock.get());
        self.clock.set(self.clock.get() + self.queue_delay);
        if let Some(secure) = self.secure_after_queue {
            self.secure.set(Some(secure));
        }
        if let Some(pid) = self.front_after_queue {
            self.fronts.replace(vec![pid]);
        }
        // Each final check owns its pending post, as on the Mac.
        PendingPost::default().run(|| checked_post(self, &request))
    }
    fn wait(&self, time: Duration) {
        self.waits.set(self.waits.get() + 1);
        self.clock.set(self.clock.get() + time);
        let mut fronts = self.fronts.borrow_mut();
        if fronts.len() > 1 {
            fronts.remove(0);
        }
        drop(fronts);
        let mut windows = self.returning_windows.borrow_mut();
        if windows.len() > 1 {
            windows.remove(0);
        }
        drop(windows);
        if self.waits.get() == 1
            && let Some(event) = self.input_on_first_wait.get()
        {
            event(self);
        }
        if let Some(change) = self.after_return_wait {
            change(self);
        }
    }
}

// The fake never needs role, title, value or clipboard-content APIs.
impl PostDesk for Fake {
    fn post_event_granted(&self) -> bool {
        self.post_event_granted.get()
    }
    fn now(&self) -> Instant {
        self.clock.get()
    }
    fn stamp(&self) -> SafetyStamp {
        if self.replace_on_refresh_stamp && self.in_final_query.get() {
            self.change_count.set(COUNT + 1);
        }
        if self.focus_after_final_check
            && self
                .checks
                .borrow()
                .iter()
                .filter(|&&check| check == "foreground")
                .count()
                >= 2
        {
            self.window.set(Some(200));
        }
        self.stamp.get()
    }
    fn current(&self, presentation: u64) -> bool {
        self.hidden && self.presentation.get() == presentation
    }
    fn frontmost(&self, refresh: impl FnOnce() -> Result<(), CopyReason>) -> Result<Option<Front>, CopyReason> {
        if self.checks.borrow().contains(&"foreground") {
            self.in_final_query.set(true);
        }
        if self.checks.borrow().contains(&"foreground")
            && let Some(change) = self.after_window_query
        {
            change(self);
        }
        if let Some(reason) = self.focus_error.get() {
            return Err(reason);
        }
        if self.busy_final.get() > 0 {
            self.busy_final.set(self.busy_final.get() - 1);
            return Err(CopyReason::PasteUnavailable);
        }
        refresh()?;
        self.checks.borrow_mut().push("foreground");
        Ok(self.front())
    }
    fn refused(&self, reason: CopyReason) -> CopyReason {
        if self.hides_typing {
            CopyReason::SecureField
        } else {
            reason
        }
    }
    fn selection_unchanged(&self, selection: &Selection) -> Result<(), CopyReason> {
        self.checks.borrow_mut().push("selection");
        match (self.selection_now.borrow().as_ref(), selection) {
            (_, Selection::Unknown) => Ok(()),
            (Some(Ok(now)), expected) if now == expected => Ok(()),
            (Some(Ok(_)), _) => Err(CopyReason::SelectionNotShown),
            (Some(Err(reason)), _) => Err(*reason),
            (None, _) => Err(CopyReason::PasteUnavailable),
        }
    }
    fn change_count(&self) -> Option<i64> {
        self.checks.borrow_mut().push("change-count");
        Some(self.change_count.get())
    }
    fn secure_input(&self) -> Option<bool> {
        self.checks.borrow_mut().push("secure-input");
        self.clock.set(self.clock.get() + self.query_delay);
        if self.replace_during_check {
            self.change_count.set(COUNT + 1);
        }
        if let Some(change) = self.after_check {
            change(self);
        }
        self.secure.get()
    }
    fn seconds_since_input(&self, event: InputPress) -> f64 {
        if let Some(error) = self.input_error {
            return error;
        }
        let index = match event {
            InputPress::Key => 0,
            InputPress::LeftMouse => 1,
            InputPress::RightMouse => 2,
            InputPress::OtherMouse => 3,
        };
        self.input_events.get()[index].map_or(f64::MAX, |event| self.clock.get().duration_since(event).as_secs_f64())
    }
    fn input_unchanged(&self, began: Instant) -> Result<(), PostResult> {
        self.checks.borrow_mut().push("input");
        check_input_since(self, began)
    }
    fn post(&self, pid: i32) -> bool {
        self.posted_windows.borrow_mut().push(self.window.get());
        self.posted_documents.borrow_mut().push(self.document.get());
        self.checks.borrow_mut().push("post");
        self.posts.borrow_mut().push(pid);
        true
    }
}

// This fake exercises macOS capture and PostEvent on every test host.
fn writer(id: &str) -> Captured {
    Captured {
        app_identity: capture::app_identity(System::Macos, id, "/invented/Writer.app"),
        paste: Ok(None),
        target: Target {
            system: System::Macos,
            app: Some(AppId {
                system: System::Macos,
                id: id.into(),
            }),
            secure_field: false,
            elevated: false,
        },
        pid: Some(42),
        window: Some(100),
        focus_failure: None,
        name: Some("Writer".into()),
        selection: Selection::Unknown,
        #[cfg(target_os = "macos")]
        diagnostic: None,
    }
}

impl LastTarget {
    /// One copy as the desktop makes it: frozen at entry, then written under the owner.
    fn copy_at(
        &self,
        stamp: SafetyStamp,
        paste_for: impl FnOnce(&Captured) -> Result<Option<AppPaste>, CopyReason>,
        write: impl FnOnce() -> Result<Option<i64>, String>,
    ) -> Result<u32, String> {
        self.write_copy(Some(self.begin_copy_at(stamp, paste_for)), write)
    }
}

fn proof() -> DeliveryTicket {
    proof_for(Some(writer("com.microsoft.word")))
}

fn proof_for(captured: Option<Captured>) -> DeliveryTicket {
    DeliveryTicket {
        policy: PolicyProof::default(),
        token: 1,
        target: CopyTarget {
            captured,
            window: None,
            presentation: PRESENTATION,
        },
        clipboard: COUNT,
        written: Instant::now(),
        stamp: SafetyStamp {
            epoch: 1,
            elapsed: Duration::ZERO,
        },
    }
}

fn copied(reason: &str) -> Delivered {
    Delivered::Copied {
        reason: serde_json::from_value(serde_json::json!(reason)).unwrap_or_else(|_| panic!("no copy reason {reason}")),
    }
}

fn pasted() -> Delivered {
    Delivered::Pasted {
        app: Some("Writer".into()),
    }
}

#[test]
fn an_editor_with_verified_window_identity_pastes_once_after_returning() {
    let desk = Fake::new();
    desk.fronts.replace(vec![7, 7, 42]);
    assert_eq!(deliver(&desk, Some(&proof()), consent(true)), pasted());
    assert_eq!(*desk.posts.borrow(), [42]);
    assert_eq!(
        *desk.checks.borrow(),
        [
            "foreground",
            "secure-input",
            "change-count",
            "selection",
            "secure-input",
            "change-count",
            "foreground",
            "input",
            "post"
        ]
    );
}

#[test]
#[cfg(target_os = "macos")]
fn granting_access_cannot_repair_a_failed_capture_without_a_fresh_external_activation() {
    for (reason, message) in [
        (CopyReason::AccessibilityRequired, "accessibility-required"),
        (CopyReason::NoPermission, "no-permission"),
    ] {
        let desk = Fake::new(); // both authorizations are now present
        let last = LastTarget::default();
        let external = || Front {
            id: Some("com.microsoft.word".into()),
            pid: 42,
            name: Some("Writer".into()),
            ..Front::default()
        };
        let failed = macos::capture_front(Some(external()), 7, false, |_| Err(reason));
        last.begin_presentation(capture::captured(System::Macos, failed, 7));
        let copy = || {
            let token = last
                .copy_at(desk.stamp.get(), |_| Ok(None), || Ok(Some(COUNT)))
                .unwrap_or_else(|error| panic!("{error}"));
            last.take_ticket(Some(token)).unwrap_or_else(|| panic!("proof"))
        };
        for _fresh_enter_in_failed_presentation in 0..2 {
            let proof = copy();
            assert_eq!(deliver(&desk, Some(&proof), consent(true)), copied(message));
            assert_eq!(desk.change_count.get(), proof.clipboard);
            assert!(desk.posts.borrow().is_empty());
        }
        let valid = macos::capture_front(Some(external()), 7, false, |_| Ok((100, Selection::Unknown, None)));
        last.begin_presentation(capture::captured(System::Macos, valid, 7));
        let proof = copy();
        desk.presentation.set(proof.target.presentation);
        assert_eq!(deliver(&desk, Some(&proof), consent(true)), pasted());
        assert_eq!(*desk.posted_windows.borrow(), [Some(100)]);
    }
}

#[test]
fn a_superseded_claimed_worker_cannot_post_even_if_citation_and_counter_match() {
    let last = LastTarget::default();
    last.begin_presentation(Some(writer("com.microsoft.word")));
    let copy = || {
        let token = last
            .copy_at(SafetyStamp::now(), |_| Ok(None), || Ok(Some(COUNT)))
            .unwrap_or_else(|e| panic!("{e}"));
        last.take_ticket(Some(token)).unwrap_or_else(|| panic!("proof"))
    };
    let request = |proof: &DeliveryTicket| {
        PostRequest::new(
            DeliveryRequest {
                pid: 42,
                id: "com.microsoft.word".into(),
                began: proof.written,
                deadline: proof.written + LATE,
            },
            proof,
        )
    };
    let a = copy();
    let b = copy();
    assert_eq!(
        last.post_if_current(&request(&a), || panic!("stale A")),
        PostResult::Refused
    );
    assert_eq!(
        last.post_if_current(&request(&b), || PostResult::Pasted),
        PostResult::Pasted
    );
    assert_eq!(
        last.post_if_current(&request(&b), || panic!("repeated B")),
        PostResult::Refused
    );
    last.begin_presentation(None);
    assert_eq!(
        last.post_if_current(&request(&a), || panic!("reopened A")),
        PostResult::Refused
    );
}

#[test]
fn a_concurrent_destination_holder_cannot_block_windows_paste_or_queue_key_downs() {
    let last = Arc::new(LastTarget::default());
    let (sent, received) = std::sync::mpsc::channel();
    // Model an IPC command holding destination ownership on the UI thread.
    let holder = last.0.lock().unwrap_or_else(|e| panic!("{e}"));
    let worker_target = last.clone();
    let posted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let worker_posted = posted.clone();
    let worker = std::thread::spawn(move || {
        let result = worker_target.post_if_ready(|| {
            worker_posted.store(true, Ordering::Release);
            true
        });
        sent.send(result).unwrap_or_else(|e| panic!("{e}"));
    });
    let result = received.recv_timeout(Duration::from_secs(1));
    // Release even on a failed assertion: the regression must never hang tests.
    drop(holder);
    worker.join().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        result.ok(),
        Some(false),
        "paste must refuse while the UI owns destination state"
    );
    assert!(
        !posted.load(Ordering::Acquire),
        "refused input must not run after the holder releases"
    );
}

#[test]
fn a_field_that_hides_typing_says_so_whether_secure_typing_or_an_unproved_target_refused_it() {
    for desk in [
        Fake {
            secure: Cell::new(Some(true)),
            hides_typing: true,
            ..Fake::new()
        },
        Fake {
            focus_error: Cell::new(Some(CopyReason::PasteUnavailable)),
            hides_typing: true,
            ..Fake::new()
        },
    ] {
        assert_eq!(deliver(&desk, Some(&proof()), consent(true)), copied("secure-field"));
        assert!(desk.posts.borrow().is_empty());
    }
}

#[test]
fn clipboard_replaced_during_the_final_check_is_never_read_or_pasted() {
    let desk = Fake {
        replace_during_check: true,
        ..Fake::new()
    };
    assert_eq!(
        deliver(&desk, Some(&proof()), consent(true)),
        copied("clipboard-changed")
    );
    assert!(desk.posts.borrow().is_empty());
    assert_eq!(*desk.checks.borrow(), ["foreground", "secure-input", "change-count"]);
}

#[test]
fn a_saved_delivery_change_revokes_a_detached_proof_without_touching_the_clipboard() {
    let last = LastTarget::default();
    let desk = Fake {
        app_id: "org.example.writer",
        ..Fake::new()
    };
    last.begin_presentation(Some(writer(desk.app_id)));
    let token = last
        .copy_at(desk.stamp.get(), |_| Ok(Some(AppPaste::Paste)), || Ok(Some(COUNT)))
        .unwrap_or_else(|e| panic!("{e}"));
    let proof = last.take_ticket(Some(token)).unwrap_or_else(|| panic!("copy proof"));
    // The worker already took its proof; removing the pending slot alone cannot revoke it.
    last.0.lock().unwrap_or_else(|e| panic!("{e}")).invalidate_policy();
    assert_eq!(deliver(&desk, Some(&proof), consent(true)), copied("paste-unavailable"));
    assert!(desk.posts.borrow().is_empty());
    assert_eq!(desk.change_count.get(), COUNT);
    let fresh = last
        .copy_at(desk.stamp.get(), |_| Ok(Some(AppPaste::CopyOnly)), || Ok(Some(COUNT)))
        .unwrap_or_else(|e| panic!("{e}"));
    let fresh = last.take_ticket(Some(fresh)).unwrap_or_else(|| panic!("fresh proof"));
    assert_eq!(deliver(&desk, Some(&fresh), consent(true)), copied("copy-only"));
    assert!(desk.posts.borrow().is_empty());
}

#[test]
#[cfg(target_os = "macos")]
fn terminals_and_missing_postevent_permission_keep_the_existing_flow() {
    let desk = Fake::new();
    let terminal = proof_for(Some(writer("com.apple.Terminal")));
    assert_eq!(deliver(&desk, Some(&terminal), consent(true)), copied("terminal"));
    let desk = Fake {
        may_post: false,
        ..Fake::new()
    };
    assert_eq!(deliver(&desk, Some(&proof()), consent(true)), copied("no-permission"));
    assert!(desk.posts.borrow().is_empty());
}

#[test]
fn a_citation_never_replaces_what_was_copied_after_return() {
    assert!(untouched_since_press(Some(4), Some(4)));
    assert!(!untouched_since_press(Some(4), Some(5)));
    // The count starts again at 1 after the highest one: only the same count is untouched.
    assert!(!untouched_since_press(Some(u32::MAX), Some(1)));
    // Unreadable now: something may have been copied.
    assert!(!untouched_since_press(Some(4), None));
    // Not a press.
    assert!(untouched_since_press(None, Some(5)));
}
