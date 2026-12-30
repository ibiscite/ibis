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

/// What the person copied after pressing Return is theirs: a citation that comes
/// later never replaces it, nor when the count can no longer be read. Without a
/// count from the press there is nothing to compare.
pub fn untouched_since_press<T: PartialEq>(pressed: Option<T>, current: Option<T>) -> bool {
    pressed.is_none() || pressed == current
}
