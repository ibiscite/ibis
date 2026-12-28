use super::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::num::NonZeroUsize;
use tickets::{Field, Focus};

struct Fake {
    stamp: Cell<SafetyStamp>,
    /// Front-most process after each wait.
    fronts: RefCell<Vec<i32>>,
    front_id: Cell<&'static str>,
    clipboard_reads: Cell<u32>,
    password: Option<bool>,
    password_queries: Option<std::sync::Arc<PasswordQueries>>,
    after_password: Option<fn(&Fake)>,
    after_focus_wait: Option<fn(&Fake, Duration)>,
    front_queries: Cell<u32>,
    after_front_query: Option<fn(&Fake)>,
    posts: RefCell<Vec<i32>>,
    generation: Cell<u64>,
    hidden: Cell<bool>,
    window: Cell<usize>,
    control: Cell<Option<NonZeroUsize>>,
    runtime: Option<Vec<i32>>,
    runtime_requested: Cell<bool>,
    before_last: Option<fn(&Fake)>,
    held_back: Cell<bool>,
    acted: Cell<bool>,
    interrupted: Cell<bool>,
    restorable: Cell<bool>,
    sequence: Cell<Option<u32>>,
    restores: RefCell<Vec<(usize, i32)>>,
    input_results: RefCell<VecDeque<u32>>,
    input_requests: RefCell<Vec<Vec<PasteEvent>>>,
    keys: RefCell<PasteKeys>,
    recovery_waits: RefCell<Vec<Duration>>,
    before_post: Option<fn(&Fake)>,
    after_recovery_wait: Option<fn(&Fake)>,
    events: RefCell<Vec<PasteEvent>>,
    control_down: Cell<bool>,
    v_down: Cell<bool>,
}

impl Fake {
    fn new(clipboard: &str) -> Self {
        Self {
            stamp: Cell::new(SafetyStamp {
                epoch: 1,
                elapsed: Duration::ZERO,
            }),
            fronts: RefCell::new(vec![42]),
            front_id: Cell::new("winword.exe"),
            clipboard_reads: Cell::new(0),
            password: Some(false),
            password_queries: None,
            after_password: None,
            after_focus_wait: None,
            front_queries: Cell::new(0),
            after_front_query: None,
            posts: RefCell::default(),
            generation: Cell::new(11),
            hidden: Cell::new(true),
            window: Cell::new(100),
            control: Cell::new(NonZeroUsize::new(101)),
            runtime: Some(vec![11, 22]),
            runtime_requested: Cell::new(false),
            before_last: None,
            held_back: Cell::new(false),
            acted: Cell::new(false),
            interrupted: Cell::new(false),
            restorable: Cell::new(true),
            sequence: Cell::new(Some(if clipboard == "other text" { 18 } else { 17 })),
            restores: RefCell::default(),
            input_results: RefCell::default(),
            input_requests: RefCell::default(),
            keys: RefCell::default(),
            recovery_waits: RefCell::default(),
            before_post: None,
            after_recovery_wait: None,
            events: RefCell::default(),
            control_down: Cell::new(false),
            v_down: Cell::new(false),
        }
    }

    fn input(&self, events: &[PasteEvent]) -> u32 {
        self.input_requests.borrow_mut().push(events.to_vec());
        let count = self
            .input_results
            .borrow_mut()
            .pop_front()
            .unwrap_or(events.len() as u32);
        assert!(count as usize <= events.len());
        for event in events.iter().take(count as usize) {
            self.events.borrow_mut().push(*event);
            match event {
                PasteEvent::ControlDown => self.control_down.set(true),
                PasteEvent::ControlUp => self.control_down.set(false),
                PasteEvent::VDown => self.v_down.set(true),
                PasteEvent::VUp => self.v_down.set(false),
            }
        }
        count
    }

    fn recovery_wait(&self, time: Duration) {
        self.recovery_waits.borrow_mut().push(time);
        if let Some(change) = self.after_recovery_wait {
            change(self);
        }
    }

    fn post_when_ready(&self, pid: i32, ready: impl Fn() -> bool) -> bool {
        self.posts.borrow_mut().push(pid);
        if let Some(change) = self.before_post {
            change(self);
        }
        self.keys
            .borrow_mut()
            .paste(|events| self.input(events), |time| self.recovery_wait(time), ready)
    }
}

impl TicketDesk for Fake {
    type Window = Focus;
    fn stamp(&self) -> SafetyStamp {
        self.stamp.get()
    }

    fn release_keys(&self) -> bool {
        self.keys
            .borrow_mut()
            .release(|events| self.input(events), |time| self.recovery_wait(time))
    }
    fn keys_unreleased(&self) -> bool {
        self.keys.borrow().pending()
    }
    fn frontmost(&self) -> Option<Front> {
        self.front_queries.set(self.front_queries.get() + 1);
        if self.held_back.get() {
            return None;
        }
        let front = self.fronts.borrow().first().map(|&pid| Front {
            app_identity: None,
            id: Some(self.front_id.get().into()),
            pid,
            window: None,
            focus_failure: None,
            name: None,
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        });
        if let Some(change) = self.after_front_query {
            change(self);
        }
        front
    }
    fn held_back(&self) -> bool {
        self.held_back.get()
    }
    fn person_acted(&self) -> bool {
        self.acted.get()
    }
    fn focused_field(&self, pid: i32, check_runtime: bool) -> Option<Field> {
        self.runtime_requested.set(check_runtime);
        if let Some(change) = self.after_password {
            change(self);
        }
        let password = self.password;
        let password = match &self.password_queries {
            Some(queries) => queries.run(pid, Duration::from_secs(1), move || password).flatten(),
            None => password,
        }?;
        Some(Field {
            password,
            runtime: if check_runtime { self.runtime.clone() } else { None },
        })
    }
    fn captured_focus(window: &Focus) -> &Focus {
        window
    }
    fn focused_control(&self, window: usize) -> Option<NonZeroUsize> {
        (self.window.get() == window).then(|| self.control.get()).flatten()
    }
    fn wait(&self, time: Duration) {
        let mut fronts = self.fronts.borrow_mut();
        if fronts.len() > 1 {
            fronts.remove(0);
        }
        if let Some(change) = self.after_focus_wait {
            change(self, time);
        }
    }

    fn generation(&self) -> u64 {
        self.generation.get()
    }
    fn picker_hidden(&self) -> bool {
        self.hidden.get()
    }
    fn restore(&self, window: &Focus, pid: i32) -> bool {
        self.restores.borrow_mut().push((window.active, pid));
        self.restorable.get()
    }
    fn window_in_front(&self, window: &Focus) -> bool {
        self.window.get() == window.active
    }
    fn check_clipboard(&self, ticket: i64) -> Result<(), CopyReason> {
        let sequence = self.sequence.get().ok_or(CopyReason::PasteUnavailable)?;
        super::check_clipboard(ticket, Some(i64::from(sequence)))
    }
    fn post_if(&self, pid: i32, ready: impl Fn() -> bool, last: impl Fn() -> bool) -> bool {
        self.post_when_ready(pid, || {
            if !ready() {
                return false;
            }
            if let Some(change) = self.before_last {
                change(self);
            }
            last()
        })
    }
}

fn focus(window: usize) -> Focus {
    Focus {
        active: window,
        control: NonZeroUsize::new(window + 1),
        runtime: Some(vec![11, 22]),
    }
}

fn ticket() -> DeliveryTicket<Focus> {
    DeliveryTicket {
        policy: PolicyProof::default(),
        token: 17,
        target: CopyTarget {
            captured: Some(writer("winword.exe")),
            window: Some(focus(100)),
            presentation: 10,
        },
        clipboard: 17,
        written: Instant::now(),
        stamp: SafetyStamp {
            epoch: 1,
            elapsed: Duration::ZERO,
        },
    }
}

fn deliver(desk: &Fake, captured: Option<&Captured>, consent: impl Fn() -> Option<bool>) -> Delivered {
    let ticket = DeliveryTicket {
        target: CopyTarget {
            captured: captured.cloned(),
            ..ticket().target
        },
        ..ticket()
    };
    deliver_ticket(desk, &ticket, consent)
}

fn writer(id: &str) -> Captured {
    // Match windows::front: its HWND belongs to CopyTarget, not Front.
    capture::captured(
        System::Windows,
        Some(Front {
            app_identity: None,
            id: Some(id.into()),
            pid: 42,
            window: None,
            focus_failure: None,
            name: Some("Writer".into()),
            elevated: false,
            selection: Selection::Unknown,
            search: None,
        }),
        7,
    )
    .unwrap_or_else(|| panic!("external Windows capture"))
}

fn copied(reason: &str) -> Delivered {
    Delivered::Copied {
        reason: serde_json::from_value(serde_json::json!(reason)).unwrap_or_else(|_| panic!("no copy reason {reason}")),
    }
}

#[test]
fn enter_posts_exactly_one_paste_to_the_captured_app_once_it_is_back_in_front() {
    for id in ["winword.exe", "WINWORD.EXE", "notepad.exe"] {
        let desk = Fake::new("[@synthetic]");
        desk.front_id.set(id);
        // The picker is still in front for two checks.
        desk.fronts.replace(vec![7, 7, 42]);
        let captured = writer(id);
        assert_eq!(captured.window, None, "Windows keeps its HWND in the ticket");
        assert!(intended_paste(
            Some(&captured),
            PastePermission {
                enabled: true,
                granted: true,
                app: None,
            }
        ));
        assert_eq!(
            deliver(&desk, Some(&captured), consent(true)),
            Delivered::Pasted {
                app: Some("Writer".into())
            }
        );
        assert_eq!(*desk.restores.borrow(), [(100, 42)]);
        assert_eq!(*desk.posts.borrow(), [42]);
    }
}

#[test]
fn the_original_control_can_take_focus_after_its_window_returns() {
    for initial in [0, 100] {
        let mut desk = Fake::new("[@synthetic]");
        desk.control.set(NonZeroUsize::new(initial));
        desk.after_focus_wait = Some(|desk, time| {
            if time == RETURN_STEP {
                desk.control.set(NonZeroUsize::new(101));
            }
        });
        assert!(matches!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            Delivered::Pasted { .. }
        ));
        assert_eq!(desk.input_requests.borrow().len(), 1);
    }
}

#[test]
fn a_click_or_key_after_the_picker_hid_keeps_the_citation_copied() {
    let clicked: fn(&Fake) = |desk| desk.acted.set(true);
    for step in 0..3 {
        let mut desk = Fake::new("[@synthetic]");
        match step {
            0 => clicked(&desk),
            1 => desk.after_password = Some(clicked),
            _ => desk.before_last = Some(clicked),
        }
        assert_eq!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            copied("target-changed")
        );
        assert!(desk.input_requests.borrow().is_empty());
    }
}

#[test]
fn a_clipboard_held_open_at_the_last_moment_is_waited_for() {
    let held: fn(&Fake) = |desk| desk.held_back.set(!desk.interrupted.replace(true));
    let unreadable: fn(&Fake) = |desk| {
        if !desk.interrupted.replace(true) {
            desk.sequence.set(None);
        }
    };
    for (early, late) in [(Some(held), None), (None, Some(unreadable))] {
        let mut desk = Fake::new("[@synthetic]");
        desk.after_password = early;
        desk.before_last = late;
        desk.after_focus_wait = Some(|desk, time| {
            if time == RETURN_STEP {
                desk.held_back.set(false);
                desk.sequence.set(Some(17));
            }
        });
        assert!(matches!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            Delivered::Pasted { .. }
        ));
        assert!(desk.interrupted.get());
        assert_eq!(desk.input_requests.borrow().len(), 1);
    }
}

#[test]
fn losing_focus_after_readiness_does_not_restart_the_wait() {
    let mut desk = Fake::new("[@synthetic]");
    desk.after_focus_wait = Some(|desk, time| {
        assert_eq!(time, SETTLE, "must not poll for a return to the original control");
        desk.control.set(None);
    });
    assert_eq!(
        deliver_ticket(&desk, &ticket(), consent(true)),
        copied("target-changed")
    );
    assert!(desk.input_requests.borrow().is_empty());
}

#[test]
fn another_control_in_the_same_window_stops_the_paste_even_at_the_last_guard() {
    for point in 0..3 {
        let mut desk = Fake::new("[@synthetic]");
        let move_focus = |desk: &Fake| desk.control.set(NonZeroUsize::new(102));
        match point {
            0 => {
                move_focus(&desk);
                desk.after_focus_wait = Some(|_, _| panic!("must not wait for a different control to change back"));
            }
            1 => desk.after_password = Some(move_focus),
            _ => desk.before_last = Some(move_focus),
        }
        assert_eq!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            copied("target-changed")
        );
        assert_eq!(desk.posts.borrow().len(), usize::from(point == 2));
        assert!(desk.input_requests.borrow().is_empty());
        #[cfg(debug_assertions)]
        assert_eq!(
            tickets::diagnosis::last(),
            (if point == 0 { "readiness" } else { "post.queue" }, "focus")
        );
    }
}

#[test]
fn missing_or_unrestored_child_focus_never_matches() {
    for (captured, current) in [(0, 0), (0, 101), (101, 0), (101, 100)] {
        let desk = Fake::new("[@synthetic]");
        let mut ticket = ticket();
        if let Some(focus) = &mut ticket.target.window {
            focus.control = NonZeroUsize::new(captured);
        }
        desk.control.set(NonZeroUsize::new(current));
        assert_eq!(deliver_ticket(&desk, &ticket, consent(true)), copied("target-changed"));
        assert!(desk.input_requests.borrow().is_empty());
    }
}

#[test]
fn a_slow_selection_does_not_discard_an_observed_runtime_id() {
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let (runtime, search) = PasswordQueries::default().selection(42, Duration::from_millis(250), move |observed| {
        let _ = observed.set(vec![11, 22]);
        let _ = blocked.recv_timeout(Duration::from_secs(2));
        Selection::of_text("Late lantern").1
    });
    let _ = release.send(());
    assert!(search.is_none());
    assert_eq!(runtime, Some(vec![11, 22]));
}

#[test]
fn elements_sharing_a_control_must_still_match_the_captured_runtime_id() {
    for runtime in [Some(vec![11, 23]), None] {
        let desk = Fake {
            runtime,
            ..Fake::new("[@synthetic]")
        };
        assert_eq!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            copied("target-changed")
        );
        assert!(desk.runtime_requested.get());
        assert!(desk.posts.borrow().is_empty());
    }
}

#[test]
fn a_stable_control_can_paste_without_an_optional_runtime_id() {
    let desk = Fake {
        runtime: None,
        ..Fake::new("[@synthetic]")
    };
    let mut ticket = ticket();
    if let Some(focus) = &mut ticket.target.window {
        focus.runtime = None;
    }
    assert!(matches!(
        deliver_ticket(&desk, &ticket, consent(true)),
        Delivered::Pasted { .. }
    ));
    assert!(!desk.runtime_requested.get());
    assert_eq!(desk.input_requests.borrow().len(), 1);
}

#[test]
#[cfg(debug_assertions)]
fn refusal_reports_the_probe_that_stopped_this_paste() {
    let mut desk = Fake::new("[@synthetic]");
    let refused = |desk: &Fake, expected| {
        assert_eq!(deliver_ticket(desk, &ticket(), consent(true)), copied("target-changed"));
        assert_eq!(tickets::diagnosis::last(), expected);
        assert!(desk.events.borrow().is_empty());
    };
    desk.window.set(101);
    refused(&desk, ("readiness.timeout", "window"));
    desk.window.set(100);
    desk.hidden.set(false);
    refused(&desk, ("prepare", "picker"));
    desk.hidden.set(true);
    desk.after_password = Some(|desk| desk.window.set(101));
    refused(&desk, ("post.queue", "window"));
}

#[test]
fn nothing_is_posted_when_the_paste_is_unsafe_or_unproven() {
    let cases: [(Fake, Captured, bool, Delivered); 6] = [
        // The process number now belongs to another app.
        (
            Fake::new("[@synthetic]"),
            writer("org.example.other"),
            true,
            copied("target-changed"),
        ),
        // A macOS bundle ID does not describe a known Windows executable.
        (
            Fake::new("[@synthetic]"),
            writer("com.microsoft.word"),
            true,
            copied("target-changed"),
        ),
        // Another app replaced the clipboard.
        (
            Fake::new("other text"),
            writer("winword.exe"),
            true,
            copied("clipboard-changed"),
        ),
        // The switch is off.
        (
            Fake::new("[@synthetic]"),
            writer("winword.exe"),
            false,
            copied("paste-off"),
        ),
        // The captured app never came back.
        (
            Fake {
                fronts: RefCell::new(vec![7]),
                ..Fake::new("[@synthetic]")
            },
            writer("winword.exe"),
            true,
            copied("target-changed"),
        ),
        // Nothing was in front.
        (
            Fake::new("[@synthetic]"),
            Captured::unknown(System::Windows),
            true,
            copied("no-target"),
        ),
    ];
    for (desk, captured, enabled, expected) in cases {
        assert_eq!(deliver(&desk, Some(&captured), consent(enabled)), expected);
        assert!(desk.posts.borrow().is_empty());
    }
}

#[test]
fn password_fields_and_apps_with_more_rights_copy_with_a_reason() {
    let desk = Fake {
        password: Some(true),
        ..Fake::new("[@synthetic]")
    };
    assert_eq!(
        deliver(&desk, Some(&writer("winword.exe")), consent(true)),
        copied("secure-field")
    );
    assert!(desk.posts.borrow().is_empty());

    let desk = Fake::new("[@synthetic]");
    let mut admin = writer("winword.exe");
    admin.target.elevated = true;
    assert_eq!(deliver(&desk, Some(&admin), consent(true)), copied("elevated-app"));
    assert!(desk.posts.borrow().is_empty());
}

#[test]
fn a_delayed_capture_cannot_overwrite_or_adopt_the_generation_of_a_newer_capture() {
    let delayed_a = ticket().target;
    let mut app_b = writer("org.example.other");
    app_b.pid = Some(84);
    let mut kept = None;
    // B finishes while A's executable name is still being looked up.
    publish_capture(
        &mut kept,
        CopyTarget {
            captured: Some(app_b.clone()),
            window: Some(focus(200)),
            presentation: 11,
        },
        11,
    );
    publish_capture(&mut kept, delayed_a, 11);
    let b = kept.as_ref().unwrap_or_else(|| panic!("B capture"));
    assert_eq!(b.captured.as_ref(), Some(&app_b));
    assert_eq!(b.window, Some(focus(200)));
    assert_eq!(b.presentation, 11);
    // Showing again with Ibis in front retains B, with that show's epoch.
    publish_capture(
        &mut kept,
        CopyTarget {
            captured: None,
            window: Some(focus(7)),
            presentation: 12,
        },
        12,
    );
    let retained = kept.unwrap_or_else(|| panic!("retained B"));
    assert_eq!(retained.captured, Some(app_b));
    assert_eq!(retained.window, Some(focus(200)));
    assert_eq!(retained.presentation, 12);
}

#[test]
fn overlapping_copy_deliveries_leave_the_newer_windows_ticket_available() {
    let desk = Fake::new("[@synthetic]");
    let state = std::sync::Mutex::new(TargetState::<Focus>::default());
    let writes = std::sync::Mutex::new(());
    // Even a repeated native sequence cannot alias a write token.
    let write = |target| {
        let attempt = CopyAttempt {
            policy: PolicyProof::default(),
            target: Some(target),
            written: Instant::now(),
            stamp: desk.stamp.get(),
        };
        write_ticket(&state, &writes, Some(attempt), || Ok(Some(17))).unwrap_or_else(|error| panic!("{error}"))
    };
    let delivery = |token| {
        let frozen = state.lock().ok().and_then(|mut state| state.take_ticket(Some(token)));
        frozen.as_ref().map_or_else(
            || copied("paste-unavailable"),
            |ticket| deliver_ticket(&desk, ticket, consent(true)),
        )
    };
    let token_a = write(ticket().target);
    // A's worker has not taken its ticket when B copies on a new presentation.
    let token_b = write(CopyTarget {
        presentation: 12,
        ..ticket().target
    });
    assert_ne!(token_a, token_b);
    desk.generation.set(13);
    assert_eq!(delivery(token_a), copied("paste-unavailable"));
    assert!(desk.restores.borrow().is_empty());
    assert!(desk.posts.borrow().is_empty());
    assert_eq!(
        delivery(token_b),
        Delivered::Pasted {
            app: Some("Writer".into())
        }
    );
    assert_eq!(delivery(token_b), copied("paste-unavailable"));
    assert_eq!(*desk.posts.borrow(), [42]);
    assert_eq!(desk.clipboard_reads.get(), 0);
}

#[test]
fn a_foreign_clipboard_owner_is_never_read_or_adopted_as_the_baseline() {
    for sequence in [Some(18), None] {
        let desk = Fake::new("foreign delayed text");
        let frozen = ticket(); // Sequence 17, sampled during Ibis's write.
        // Replacement occurs before the worker even starts.
        desk.sequence.set(sequence);
        assert_eq!(
            deliver_ticket(&desk, &frozen, consent(true)),
            copied(if sequence.is_some() {
                "clipboard-changed"
            } else {
                "paste-unavailable"
            })
        );
        assert_eq!(desk.clipboard_reads.get(), 0);
        assert!(desk.restores.borrow().is_empty());
        assert!(desk.posts.borrow().is_empty());
    }
    let desk = Fake::new("contents must not be requested even for our sequence");
    assert!(matches!(
        deliver_ticket(&desk, &ticket(), consent(true)),
        Delivered::Pasted { .. }
    ));
    assert_eq!(desk.clipboard_reads.get(), 0);
    assert_eq!(*desk.restores.borrow(), [(100, 42)]);
}

#[test]
fn partial_send_input_releases_every_key_left_down_by_the_inserted_prefix() {
    use PasteEvent::*;
    for (inserted, expected) in [
        (0, vec![]),
        (1, vec![ControlDown, ControlUp]),
        (2, vec![ControlDown, VDown, VUp, ControlUp]),
        (3, vec![ControlDown, VDown, VUp, ControlUp]),
        (4, vec![ControlDown, VDown, VUp, ControlUp]),
    ] {
        let desk = Fake::new("[@synthetic]");
        desk.input_results.borrow_mut().push_back(inserted);
        let delivered = deliver_ticket(&desk, &ticket(), consent(true));
        // V went down with Ctrl from two events on: the app has the paste.
        if inserted >= 2 {
            assert!(matches!(delivered, Delivered::Pasted { .. }), "prefix {inserted}");
        } else {
            assert_eq!(delivered, copied("paste-unavailable"), "prefix {inserted}");
        }
        assert_eq!(*desk.events.borrow(), expected, "prefix {inserted}");
        assert!(!desk.control_down.get(), "Control left down by prefix {inserted}");
        assert!(!desk.v_down.get(), "V left down by prefix {inserted}");
    }
}

#[test]
fn blocked_key_ups_are_retained_and_recovered_before_any_later_paste() {
    for prefix in [1, 2, 3] {
        let desk = Fake::new("[@synthetic]");
        let releases = if prefix == 2 { 2 } else { 1 };
        desk.input_results.borrow_mut().push_back(prefix);
        desk.input_results
            .borrow_mut()
            .extend(std::iter::repeat_n(0, 3 * releases));
        let delivered = deliver_ticket(&desk, &ticket(), consent(true));
        // Once V went down the app has the paste: it is reported as pasted, never
        // as copied with a prompt to paste again, and the keys stay pending.
        if prefix >= 2 {
            assert!(matches!(delivered, Delivered::Pasted { .. }), "prefix {prefix}");
        } else {
            assert_eq!(delivered, copied("key-release-failed"));
        }
        assert!(desk.control_down.get());
        assert_eq!(desk.v_down.get(), prefix == 2);
        assert!(desk.keys_unreleased());
        assert_eq!(desk.recovery_waits.borrow().len(), 2);

        // Another delivery cannot inject new key-downs while cleanup is blocked.
        let requests = desk.input_requests.borrow().len();
        desk.input_results
            .borrow_mut()
            .extend(std::iter::repeat_n(0, 3 * releases));
        assert_eq!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            copied("key-release-failed")
        );
        assert_eq!(desk.posts.borrow().len(), 1);
        assert_eq!(desk.input_requests.borrow().len() - requests, 3 * releases);

        // The next copy-only delivery still releases the retained keys.
        assert_eq!(deliver_ticket(&desk, &ticket(), consent(false)), copied("paste-off"));
        assert!(!desk.keys_unreleased());
        assert!(!desk.control_down.get());
        assert!(!desk.v_down.get());
        assert_eq!(desk.posts.borrow().len(), 1);
        assert!(matches!(
            deliver_ticket(&desk, &ticket(), consent(true)),
            Delivered::Pasted { .. }
        ));
    }
}

#[test]
fn an_expired_delivery_can_release_pending_keys_but_cannot_inject_a_new_paste() {
    let desk = Fake::new("[@synthetic]");
    desk.keys.borrow_mut().control = true;
    desk.control_down.set(true);
    let mut ticket = ticket();
    ticket.written -= LATE;
    assert_eq!(deliver_ticket(&desk, &ticket, consent(true)), copied("paste-expired"));
    assert!(desk.posts.borrow().is_empty());
    assert_eq!(*desk.input_requests.borrow(), [vec![PasteEvent::ControlUp]]);
    assert!(desk.restores.borrow().is_empty(), "expired work must not steal focus");
    assert!(!desk.keys_unreleased());
    assert!(!desk.control_down.get());
}

#[test]
fn executable_display_names_run_off_thread_and_fall_back_on_failure_or_timeout() {
    let caller = std::thread::current().id();
    // The name has 50 ms, thread start included, which a busy computer can
    // spend before the worker runs: one of a few tries must get it.
    let named = (0..10).any(|_| {
        display_name(&QueryWorker::default(), "writer.exe".into(), move || {
            assert_ne!(std::thread::current().id(), caller);
            Some("Synthetic Writer".into())
        }) == "Synthetic Writer"
    });
    assert!(named, "a prompt name never arrived");
    assert_eq!(
        display_name(&QueryWorker::default(), "writer.exe".into(), || None),
        "writer.exe"
    );
    let (release, blocked) = std::sync::mpsc::channel::<()>();
    let started = Instant::now();
    let name = display_name(&QueryWorker::default(), "writer.exe".into(), move || {
        let _ = blocked.recv_timeout(Duration::from_secs(1));
        Some("Late description".into())
    });
    let elapsed = started.elapsed();
    let _ = release.send(());
    assert_eq!(name, "writer.exe");
    assert!(
        elapsed < Duration::from_millis(500),
        "optional name blocked capture for {elapsed:?}"
    );
}

#[test]
fn a_clipboard_replaced_during_the_last_front_probe_is_caught_before_the_keys() {
    // A successful delivery asks for the front app four times; the last is
    // inside the final check that runs just before the key-downs.
    let mut desk = Fake::new("[@synthetic]");
    desk.after_front_query = Some(|desk| {
        if desk.front_queries.get() == 4 {
            desk.sequence.set(Some(18));
        }
    });
    assert_eq!(
        deliver_ticket(&desk, &ticket(), consent(true)),
        copied("clipboard-changed")
    );
    assert!(desk.events.borrow().is_empty());
}
