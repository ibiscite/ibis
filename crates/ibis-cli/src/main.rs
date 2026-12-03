//! Native streams over the shared CLI parser and engine dispatcher.
mod stdio;
mod word;

use std::io::IsTerminal;
fn main() -> std::process::ExitCode {
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().collect();
    #[cfg(unix)]
    if arguments
        .get(1)
        .is_some_and(|arg| arg == ibis_sources::adapter::GUARD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis_sources::adapter::run_guard());
    }
    // The PDF extractor's child process, started only by `ibis` itself; it
    // reads no settings and opens no library (decision 0055).
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::pdf::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis::pdf_text::run_child(&arguments[2..]));
    }
    // The document child, started only by `ibis` itself: it parses one
    // document's bytes from stdin and reads no settings (decision 0060).
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::document::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(ibis::run_document_child());
    }
    // A built-in source adapter, started only by `ibis` itself (decision 0056).
    if arguments
        .get(1)
        .is_some_and(|argument| argument == ibis_sources::adapter::CHILD_ARGUMENT)
    {
        return std::process::ExitCode::from(match arguments.get(2).and_then(|name| name.to_str()) {
            Some(ibis_sources::adapter::ENDNOTE) => {
                ibis_sources::endnote::serve(std::io::stdin().lock(), std::io::stdout().lock())
            }
            _ => 2,
        });
    }
    // The shared child runner kills and reaps its groups before we exit on
    // SIGINT/SIGTERM. Child executables retain their normal signal masks.
    #[cfg(unix)]
    let termination = match ibis_sources::adapter::exit_on_termination() {
        Ok(termination) => termination,
        Err(_) => return std::process::ExitCode::from(70),
    };
    #[cfg(target_os = "macos")]
    if arguments.len() == 2 && arguments[1] == "__picker_endpoint" {
        let status = match ibis::daemon::picker_endpoint() {
            Ok(()) => 0,
            Err(error) if error.kind() == std::io::ErrorKind::Unsupported => 6,
            // A runtime directory or socket that is not the person's own.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => 7,
            Err(_) => 5,
        };
        termination.exit(status);
    }
    let picker = match arguments.as_slice() {
        [_, mode] if mode == "__picker_stdio" => Some(ibis::daemon::picker_stdio(false)),
        [_, mode, profile] if cfg!(target_os = "linux") && mode == "__picker_stdio" && profile == "--nightly" => {
            Some(ibis::daemon::picker_stdio(true))
        }
        [_, mode] if mode == "__picker_daemon" => Some(ibis::daemon::picker_daemon(false)),
        [_, mode, profile] if cfg!(target_os = "linux") && mode == "__picker_daemon" && profile == "--nightly" => {
            Some(ibis::daemon::picker_daemon(true))
        }
        _ => None,
    };
    if let Some(result) = picker {
        let status = if result.is_ok() { 0 } else { 5 };
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    if arguments.len() == 2 && arguments[1] == "daemon" {
        let status = ibis::run_daemon();
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    if arguments.get(1).is_some_and(|argument| argument == "__word") {
        let status = word::run(arguments);
        #[cfg(unix)]
        termination.exit(status);
        #[cfg(not(unix))]
        return std::process::ExitCode::from(status);
    }
    let output = std::io::stdout();
    let mode = ibis::OutputMode::Streams {
        stdout: output.is_terminal(),
        stderr: std::io::stderr().is_terminal(),
        stdin: std::io::stdin().is_terminal(),
    };
    let status = if ibis::server::uses_framed_stdio(&arguments) {
        stdio::run(arguments, output, mode)
    } else {
        ibis::run(arguments, std::io::stdin().lock(), output, std::io::stderr(), mode)
    };
    #[cfg(unix)]
    termination.exit(status);
    #[cfg(not(unix))]
    std::process::ExitCode::from(status)
}
