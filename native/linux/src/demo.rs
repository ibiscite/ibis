//! The Demo as Ibis starts it: a second Ibis on a settings folder of its own,
//! so nothing in it can reach the person's library, settings or tray.
//!
//! `ibis __demo_profile` makes the folder and removes it when its input
//! closes. The Demo says over its output when it is in front, or when it wants
//! another library; Ibis passes on the shortcut, which only Ibis can hear.
use crate::{demo_window, word};
use adw::prelude::*;
use gtk::{gio, glib};
use std::{
    cell::{Cell, RefCell},
    ffi::{OsStr, OsString},
    rc::Rc,
};

#[derive(Default)]
pub struct Demo {
    running: RefCell<Option<Rc<Running>>>,
    starting: Cell<bool>,
}

struct Running {
    process: gio::Subprocess,
    input: gio::OutputStream,
    in_front: Cell<bool>,
}

impl Running {
    fn tell(&self, line: &str) {
        let _ = self
            .input
            .write_all(format!("{line}\n").as_bytes(), gio::Cancellable::NONE);
    }
}

/// The settings folder, for as long as this lives.
struct Profile {
    folder: OsString,
    keeper: gio::OutputStream,
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = self.keeper.close(gio::Cancellable::NONE);
    }
}

type Pipes = (gio::Subprocess, gio::OutputStream, gio::DataInputStream);

fn spawn(launcher: &gio::SubprocessLauncher, arguments: &[&OsStr]) -> Option<Pipes> {
    let process = launcher.spawn(arguments).ok()?;
    let input = process.stdin_pipe()?;
    let output = gio::DataInputStream::new(&process.stdout_pipe()?);
    Some((process, input, output))
}

fn pipes() -> gio::SubprocessLauncher {
    gio::SubprocessLauncher::new(gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDOUT_PIPE)
}

async fn line(output: &gio::DataInputStream) -> Option<OsString> {
    use std::os::unix::ffi::OsStringExt;
    let line = output.read_line_future(glib::Priority::DEFAULT).await.ok()??;
    Some(OsString::from_vec(line.to_vec()))
}

impl Profile {
    async fn make(library: Option<&OsStr>) -> Option<Self> {
        let binary = std::env::current_exe().ok()?.with_file_name("ibis");
        let mut arguments = vec![binary.as_os_str(), OsStr::new("__demo_profile")];
        arguments.extend(library);
        let (_, keeper, output) = spawn(&pipes(), &arguments)?;
        let folder = line(&output).await?;
        Some(Self { folder, keeper })
    }
}

impl Demo {
    /// Opens the Demo, or brings the open one forward.
    pub fn open(self: &Rc<Self>, app: &adw::Application, shortcut: Option<String>) {
        let running = self.running.borrow().clone();
        if let Some(running) = running {
            running.tell("present");
        } else {
            self.start(app, shortcut, None);
        }
    }

    /// The Demo takes the shortcut while it is in front.
    pub fn summon(&self, token: Option<&str>) -> bool {
        let running = self.running.borrow().clone();
        let Some(running) = running.filter(|running| running.in_front.get()) else {
            return false;
        };
        running.tell(&format!("cite {}", token.unwrap_or_default()));
        true
    }

    fn start(self: &Rc<Self>, app: &adw::Application, shortcut: Option<String>, library: Option<OsString>) {
        if self.starting.replace(true) {
            return;
        }
        let owner = Rc::clone(self);
        let app = app.clone();
        glib::spawn_future_local(async move {
            // The tray may be missing; the Demo still outlives the window it was opened from.
            let _hold = app.hold();
            let opened = Self::launch(shortcut.as_deref(), library.as_deref()).await;
            owner.starting.set(false);
            let previous = owner.running.borrow().clone();
            let Some((running, output, profile)) = opened else {
                match previous {
                    Some(previous) => previous.tell("import-failed"),
                    None => crate::notify("demo", &word("picker-native-request-failed")),
                }
                return;
            };
            let running = Rc::new(running);
            owner.running.replace(Some(Rc::clone(&running)));
            if let Some(previous) = previous {
                previous.tell("end");
            }
            while let Some(said) = line(&output).await {
                let said = said.to_string_lossy();
                match said.split_once(' ').unwrap_or((&said, "")) {
                    (demo_window::IN_FRONT, _) => running.in_front.set(true),
                    (demo_window::BEHIND, _) => running.in_front.set(false),
                    (demo_window::LIBRARY, path) => {
                        let library = (!path.is_empty()).then(|| path.into());
                        owner.start(&app, shortcut.clone(), library);
                    }
                    _ => {}
                }
            }
            let _ = running.process.wait_future().await;
            owner
                .running
                .borrow_mut()
                .take_if(|current| Rc::ptr_eq(current, &running));
            drop(profile);
        });
    }

    async fn launch(
        shortcut: Option<&str>,
        library: Option<&OsStr>,
    ) -> Option<(Running, gio::DataInputStream, Profile)> {
        let profile = Profile::make(library).await?;
        let launcher = pipes();
        launcher.setenv("IBIS_CONFIG_DIR", &profile.folder, true);
        let program = std::env::current_exe().ok()?;
        let (process, input, output) = spawn(
            &launcher,
            &[
                program.as_os_str(),
                OsStr::new(demo_window::FLAG),
                OsStr::new(shortcut.unwrap_or_default()),
            ],
        )?;
        let running = Running {
            process,
            input,
            in_front: Cell::new(false),
        };
        Some((running, output, profile))
    }
}
