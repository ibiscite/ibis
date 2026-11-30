//! macOS policy for a disposable local-file I/O worker.
use std::ffi::c_int;

// Darwin's <sys/resource.h>. Scope the policy to the file I/O worker.
const MATERIALIZE_DATALESS_FILES: c_int = 3;
const SCOPE_THREAD: c_int = 1;
const MATERIALIZATION_OFF: c_int = 1;

unsafe extern "C" {
    fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
    #[cfg(test)]
    fn getiopolicy_np(kind: c_int, scope: c_int) -> c_int;
}

pub(crate) fn disable() -> std::io::Result<()> {
    // SAFETY: All arguments are the documented Darwin constants. This changes
    // only the calling thread's policy and neither borrows nor returns memory.
    if unsafe { setiopolicy_np(MATERIALIZE_DATALESS_FILES, SCOPE_THREAD, MATERIALIZATION_OFF) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zotero_local::closed::{trusted_folder, with_local_file};
    use std::io::Read;
    use std::sync::Arc;
    use std::time::Duration;

    fn policy() -> c_int {
        // SAFETY: Both arguments are Darwin constants, and no memory is passed.
        unsafe { getiopolicy_np(MATERIALIZE_DATALESS_FILES, SCOPE_THREAD) }
    }

    #[test]
    fn local_read_disables_materialization_on_the_worker_only() {
        let root = tempfile::tempdir().unwrap_or_else(|_| panic!("invented PDF directory"));
        let path = trusted_folder(root.path()).join("invented.pdf");
        let contents = b"%PDF-1.7\nInvented page bytes\n";
        assert!(std::fs::write(&path, contents).is_ok());
        let caller = policy();
        assert!(caller >= 0);
        let captured = with_local_file(&path, Arc::new(|| false), Duration::from_secs(2), |mut file| {
            let worker = policy();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map(|_| (worker, bytes))
        });
        let Ok(Some(Ok((worker, bytes)))) = captured else {
            panic!("the resident fixture should be read in its worker");
        };
        assert_eq!(worker, MATERIALIZATION_OFF);
        assert_eq!(bytes, contents);
        assert_eq!(policy(), caller);
    }
}
