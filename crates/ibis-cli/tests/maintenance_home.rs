//! Keep maintenance commands inside the invented home.

use std::{path::Path, process::Command};

pub(super) fn isolate(command: &mut Command, home: &Path) {
    command.env_remove("CODEX_HOME").env_remove("COPILOT_HOME");
    if cfg!(windows) {
        // Word's registry and certificate tools are resolved under SystemRoot.
        // The test home has no System32 tools to reach the real add-in.
        command.env("USERPROFILE", home).env("SystemRoot", home);
    }
}
