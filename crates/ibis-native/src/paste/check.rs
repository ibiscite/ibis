use ibis_core::destination::CopyReason;

/// Match the exact write, never its text. Native probes provide a pasteboard
/// count, a clipboard sequence number or a local content provider identity.
pub fn check_clipboard<T: PartialEq>(written: T, current: Option<T>) -> Result<(), CopyReason> {
    if current == Some(written) {
        Ok(())
    } else {
        Err(CopyReason::ClipboardChanged)
    }
}
