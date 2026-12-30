use super::*;
use gtk::gio;

#[test]
fn private_or_protected_accessibility_attributes_rule_out_a_read() {
    for (name, value) in [
        ("private-browsing", "true"),
        ("incognito", "1"),
        ("text-input-type", "password"),
        ("protected", "true"),
    ] {
        assert!(sensitive(&HashMap::from([(name.to_owned(), value.to_owned())])));
    }
    assert!(!sensitive(&HashMap::from([("private".into(), "false".into())])));
}

struct Editor(gio::Subprocess, gio::DataInputStream);

impl Drop for Editor {
    fn drop(&mut self) {
        self.0.force_exit();
    }
}

impl Editor {
    async fn command(&self, action: &str) {
        if !action.is_empty() {
            self.0
                .stdin_pipe()
                .unwrap()
                .write_all(format!("{action}\n").as_bytes(), gio::Cancellable::NONE)
                .unwrap();
        }
        let reply = glib::future_with_timeout(Duration::from_secs(5), self.1.read_line_future(glib::Priority::DEFAULT))
            .await
            .unwrap()
            .unwrap();
        assert!(reply.is_some());
    }

    async fn open(&self, focus: &Focus, action: &str) -> Source {
        let pid = self.0.identifier().unwrap().parse().unwrap();
        focus.field.take();
        focus.at_spi.take();
        self.command(action).await;
        glib::future_with_timeout(Duration::from_secs(4), async {
            loop {
                // A new GTK process announces its focus before anyone can ask about it.
                if let Some(source) = focus.source(pid, "invented-editor")
                    && let Ok(bus) = accessibility_bus().await
                    && source
                        .get::<u32>(&bus, &source.field, ACCESSIBLE, "GetRole", &())
                        .await
                        .is_some()
                {
                    assert!(focus.source(pid, "org.gnome.console").is_none());
                    return source;
                }
                glib::timeout_future(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the GTK peer must announce the active window and focused object")
    }
}

#[gtk::test]
#[ignore = "requires a disposable display and accessibility bus"]
fn only_the_opening_field_can_supply_a_short_clue() {
    assert!(ibis_os::paths::test_profile());
    glib::MainContext::default().block_on(async {
        let focus = Focus::default();
        focus.watch_at_spi();
        let child = gio::Subprocess::newv(
            &[
                "/usr/bin/python3".as_ref(),
                "-c".as_ref(),
                include_str!("editor.py").as_ref(),
            ],
            gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE,
        )
        .unwrap();
        let peer = Editor(child.clone(), gio::DataInputStream::new(&child.stdout_pipe().unwrap()));
        peer.command("").await;
        let allow = || async {
            Some(PasteChoice {
                enabled: true,
                preference: None,
            })
        };
        let read = |mut source: Source| async move {
            source.start = Instant::now();
            source.read_with(allow()).await
        };
        let mut first = peer.open(&focus, "paper").await;
        for (enabled, preference) in [(false, None), (true, Some(AppPaste::CopyOnly))] {
            assert!(
                first
                    .read_with(async { Some(PasteChoice { enabled, preference }) })
                    .await
                    .is_none()
            );
        }
        first.start = Instant::now();
        assert!(matches!(first.read_with(allow()).await, Some(PickerTouch::Selected { text }) if text == "Marée 2042"));
        let mut other = peer.open(&focus, "paper").await;
        assert_ne!(first.frame, other.frame);
        std::mem::swap(&mut first.frame, &mut other.frame);
        assert!(read(first).await.is_none());
        let field = || focus.source(other.pid, "invented-editor").unwrap();
        peer.command("move").await;
        assert!(read(field()).await.is_none());
        peer.command("select").await;
        let changed = field();
        peer.command("change").await;
        assert!(read(changed).await.is_none());
        let closed = field();
        peer.command("close").await;
        assert!(read(closed).await.is_none());
        assert!(read(peer.open(&focus, "password").await).await.is_none());
        let slow = peer.open(&focus, "paper").await;
        peer.command("late").await;
        assert!(read(slow).await.is_none());
        peer.command("").await;
        assert!(matches!(read(field()).await, Some(PickerTouch::Selected { .. })));
        let stuck = field();
        child.send_signal(19); // SIGSTOP. Drop kills the disposable peer even on failure.
        assert!(
            glib::future_with_timeout(Duration::from_secs(1), read(stuck))
                .await
                .unwrap()
                .is_none()
        );
    });
}
