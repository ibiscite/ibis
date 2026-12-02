//! A temporary home that the engine accepts as its runtime root.

use std::path::Path;

/// Create a home under `parent` that is private (`0700`) like `/run/user/UID`.
///
/// On Unix this also sets this test process's umask to Ubuntu's default
/// (`0002`), which every child inherits. Every run then checks that Ibis gives
/// its own runtime files explicit modes, whatever umask the runner has.
pub fn private_home(parent: &Path) -> tempfile::TempDir {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use nix::sys::stat::{Mode, umask};
        use std::os::unix::fs::PermissionsExt;
        umask(Mode::from_bits_truncate(0o002));
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.tempdir_in(parent).unwrap()
}
