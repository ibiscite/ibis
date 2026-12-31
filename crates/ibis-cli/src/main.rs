//! Native streams over the shared CLI parser and engine dispatcher.
mod crash;
mod stdio;

use ibis_core::contract::{Envelope, ErrorCode, ExitCode};
use std::io::{self, IsTerminal, Write};

fn main() -> std::process::ExitCode {
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let [_, ask, file] = arguments.as_slice()
        && ask == ibis_os::atomic_file::ASK_ARGUMENT
    {
        return ibis_engine::write::answer_idle(file.as_ref()).into();
    }
    #[cfg(target_os = "macos")]
    ibis_os::atomic_file::ask_in_child();
    #[cfg(target_os = "macos")]
    if arguments.len() == 2 && arguments[1] == "__install_image" {
        return if ibis_engine::updates::install_image().is_ok() {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    if arguments.len() == 2 && arguments[1] == "__register_addons" {
        return if ibis_engine::updates::Installation::running().is_some()
            && ibis_engine::libreoffice::register_if_available().is_ok()
        {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    if let [_, mode, after] = arguments.as_slice()
        && mode == "__apply_update"
        && let Some(pid) = after.to_str().and_then(|s| s.parse().ok())
    {
        return match ibis_engine::updates::apply_update(pid) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Update failed: {error:?}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    #[cfg(unix)]
    if arguments
        .get(1)
        .is_some_and(|arg| arg == ibis_sources::adapter::GUARD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis_sources::adapter::run_guard());
    }
    if arguments
        .get(1)
        .is_some_and(|arg| arg == ibis_sources::pdf::render::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(if arguments.len() == 2 { ibis::render::run() } else { 2 });
    }
    // The PDF extractor's child process, started only by `ibis` itself; it
    // reads no settings and opens no library.
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::pdf::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis::pdf_text::run_child(&arguments[2..]));
    }
    // The document child, started only by `ibis` itself: it parses one
    // document's bytes from stdin and reads no settings.
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::document::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis::run_document_child());
    }
    // A built-in source adapter, started only by `ibis` itself.
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::adapter::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(match arguments.get(2).and_then(|name| name.to_str()) {
            Some(ibis_sources::adapter::ENDNOTE) => {
                ibis_sources::endnote::serve(std::io::stdin().lock(), std::io::stdout().lock())
            }
            Some(ibis_sources::adapter::BOOKMARKS) => {
                ibis_sources::bookmarks::serve(std::io::stdin().lock(), std::io::stdout().lock())
            }
            _ => 2,
        });
    }
    // The shared child runner kills and reaps its groups before we exit on
    // SIGINT/SIGTERM. Child executables retain their normal signal masks.
    #[cfg(unix)]
    let termination = match ibis_sources::adapter::exit_on_termination() {
        Ok(termination) => termination,
        Err(_) => return std::process::ExitCode::from(ExitCode::Internal.value()),
    };
    if arguments.len() == 2 && arguments[1] == "__daemon_status" {
        let status = match ibis::daemon::status()
            .and_then(|status| serde_json::to_writer(io::stdout().lock(), &status).map_err(io::Error::other))
        {
            Ok(()) => ExitCode::Ok.value(),
            Err(_) => ExitCode::Internal.value(),
        };
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    ibis::finish_clearing();
    // A daemon panic leaves a small local report the app offers to copy; nothing is sent.
    if matches!(
        arguments.get(1).and_then(|argument| argument.to_str()),
        Some("daemon" | "__app_engine" | "__private_engine")
    ) {
        crash::install();
    }
    if let Some(status) = ibis::demo::run(&arguments) {
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    let picker = match arguments.as_slice() {
        [_, mode] if mode == "__picker_link" => Some(stdio::relay(ibis_link::Kind::Pane)),
        [_, mode] if mode == "__rpc_link" => Some(stdio::rpc(false)),
        [_, mode, flag] if mode == "__rpc_link" && flag == "--app-libraries" => Some(stdio::rpc(true)),
        [_, mode] if mode == "__picker_stdio" => Some(ibis::daemon::picker_stdio()),
        _ => None,
    };
    if let Some(result) = picker {
        if let Err(error) = &result {
            eprintln!("ibis: {}", error.kind());
        }
        let status = if result.is_ok() { 0 } else { 5 };
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    let stdout = io::stdout();
    let mode = ibis::OutputMode::Streams {
        stdout: stdout.is_terminal(),
        stderr: io::stderr().is_terminal(),
        stdin: io::stdin().is_terminal(),
    };
    // A Windows console shows colour codes as text until a program switches them on.
    #[cfg(windows)]
    for console in [console::Term::stdout(), console::Term::stderr()] {
        let _ = console.features().colors_supported();
    }
    let status = guarded(stdout, ibis::json_before_options_end(&arguments), |output| {
        if arguments.len() == 2
            && matches!(
                arguments[1].to_str(),
                Some("daemon" | "__app_engine" | "__private_engine")
            )
        {
            return ibis::run_daemon();
        }
        if ibis::server::uses_framed_stdio(&arguments) {
            let code = stdio::run(arguments, &mut *output, mode);
            // Framing reduces write errors to FrameError::Io. Keep the
            // original pipe status at the native stdout boundary.
            if output.closed && code == ExitCode::Internal.value() {
                ExitCode::Ok.value()
            } else {
                code
            }
        } else {
            let status = ibis::run(arguments, io::stdin().lock(), output, io::stderr(), mode);
            ibis::tell_news(&mut io::stderr(), mode);
            status
        }
    });
    #[cfg(unix)]
    termination.exit(status);
    #[cfg(not(unix))]
    std::process::ExitCode::from(status)
}

fn guarded<W: Write>(stdout: W, json: bool, run: impl FnOnce(&mut CommandOutput<W>) -> u8) -> u8 {
    let mut output = CommandOutput {
        stdout,
        written: false,
        closed: false,
    };
    // The default hook still prints the panic to stderr for the person.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut output))) {
        Ok(status) => status,
        Err(_) => {
            if json && !output.written {
                let envelope = Envelope::<serde_json::Value>::failure(ErrorCode::Internal);
                if serde_json::to_writer(&mut output, &envelope).is_ok() {
                    let _ = output.write_all(b"\n").and_then(|()| output.flush());
                }
            }
            ExitCode::Internal.value()
        }
    }
}

struct CommandOutput<W> {
    stdout: W,
    written: bool,
    closed: bool,
}

impl<W> CommandOutput<W> {
    fn observe<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        self.closed |= result
            .as_ref()
            .is_err_and(|error| error.kind() == io::ErrorKind::BrokenPipe);
        result
    }
}

impl<W: Write> Write for CommandOutput<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.stdout.write(bytes);
        self.written |= result.as_ref().is_ok_and(|&count| count > 0);
        self.observe(result)
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = self.stdout.flush();
        self.observe(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panics_emit_one_internal_envelope_only_before_stdout_is_written() {
        let mut stdout = Vec::new();
        let status = guarded(&mut stdout, true, |_| panic!("invented panic payload"));
        assert_eq!(status, ExitCode::Internal.value());
        let envelope = Envelope::<serde_json::Value>::failure(ErrorCode::Internal);
        assert_eq!(
            stdout,
            format!("{}\n", serde_json::to_string(&envelope).unwrap()).as_bytes()
        );

        stdout.clear();
        let status = guarded(&mut stdout, true, |output| {
            output.write_all(b"already written\n").unwrap();
            panic!("invented panic payload");
        });
        assert_eq!(status, ExitCode::Internal.value());
        assert_eq!(stdout, b"already written\n");

        stdout.clear();
        let status = guarded(&mut stdout, false, |_| panic!("invented panic payload"));
        assert_eq!(status, ExitCode::Internal.value());
        assert!(stdout.is_empty());
    }
}
